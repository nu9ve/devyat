//! From the captured BGRA picture to the NV12 the encoder takes, cut and scaled by the video processor of the
//! graphics card. The CPU never sees a pixel.

use crate::d3d::Device;
use crate::geometry::{PixelRect, place};
use crate::screen::CapturedFrame;
use std::mem::ManuallyDrop;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_TEX2D_ARRAY_VPOV, D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_TEXTURE2D_DESC,
    D3D11_VIDEO_COLOR, D3D11_VIDEO_COLOR_0, D3D11_VIDEO_COLOR_RGBA,
    D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
    D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT, D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0,
    D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
    D3D11_VPIV_DIMENSION_TEXTURE2D, D3D11_VPOV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2DARRAY, ID3D11Texture2D, ID3D11VideoContext1, ID3D11VideoDevice,
    ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorInputView,
    ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_RATIONAL,
};
use windows::core::{Error, Interface, Result};

/// A texture that holds one picture, maybe as one slice of an array.
#[derive(Clone)]
pub(crate) struct Picture {
    pub texture: ID3D11Texture2D,
    pub slice: u32,
}

/// Draws captured pictures into pictures of a fixed size.
pub(crate) struct Converter {
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext1,
    crop: Option<PixelRect>,
    output: (u32, u32),
    frames_per_second: u32,
    stage: Option<Stage>,
}

/// The processor for one size of captured texture.
struct Stage {
    input: (u32, u32),
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
}

impl Converter {
    pub fn new(
        device: &Device,
        crop: Option<PixelRect>,
        output: (u32, u32),
        frames_per_second: u32,
    ) -> Result<Self> {
        Ok(Self {
            device: device.raw().cast()?,
            context: device.context().cast()?,
            crop,
            output,
            frames_per_second,
            stage: None,
        })
    }

    /// Whether the card turns BGRA into NV12 at this size.
    pub fn is_supported(&self) -> Result<bool> {
        let enumerator = self.enumerator(self.output)?;
        // SAFETY: a live enumerator; both calls only answer with flags.
        let (input, output) = unsafe {
            (
                enumerator.CheckVideoProcessorFormat(DXGI_FORMAT_B8G8R8A8_UNORM)?,
                enumerator.CheckVideoProcessorFormat(DXGI_FORMAT_NV12)?,
            )
        };
        Ok(
            input & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT.0 as u32 != 0
                && output & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT.0 as u32 != 0,
        )
    }

    /// Draws `frame` into `target`, with black bands where it does not reach.
    pub fn draw(&mut self, frame: &CapturedFrame, target: &Picture) -> Result<()> {
        let size = describe(frame.texture());
        let input = (size.Width, size.Height);
        let stage = match self.stage.take() {
            Some(stage) if stage.input == input => stage,
            _ => self.prepare(input)?,
        };
        let result = self.blit(&stage, frame, target);
        self.stage = Some(stage);
        result
    }

    fn blit(&self, stage: &Stage, frame: &CapturedFrame, target: &Picture) -> Result<()> {
        // A window that is growing reports more content than its texture holds, for one frame.
        let content = (
            frame.width().min(stage.input.0 as i32),
            frame.height().min(stage.input.1 as i32),
        );
        let output = (self.output.0 as i32, self.output.1 as i32);
        let placement = place(content, self.crop, output);
        let source: RECT = placement.source.into();
        let destination: RECT = placement.target.into();
        let input = self.input_view(stage, frame.texture())?;
        let view = self.output_view(stage, target)?;
        let streams = [D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            pInputSurface: ManuallyDrop::new(Some(input)),
            ..Default::default()
        }];
        // SAFETY: every object comes from this device, the rectangles are inside both pictures and outlive the
        // calls, and the stream points to no other surfaces.
        let result = unsafe {
            self.context.VideoProcessorSetStreamSourceRect(
                &stage.processor,
                0,
                true,
                Some(&source),
            );
            self.context.VideoProcessorSetStreamDestRect(
                &stage.processor,
                0,
                true,
                Some(&destination),
            );
            self.context
                .VideoProcessorBlt(&stage.processor, &view, 0, &streams)
        };
        let [stream] = streams;
        drop(ManuallyDrop::into_inner(stream.pInputSurface));
        result
    }

    fn enumerator(&self, input: (u32, u32)) -> Result<ID3D11VideoProcessorEnumerator> {
        let rate = DXGI_RATIONAL {
            Numerator: self.frames_per_second,
            Denominator: 1,
        };
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: input.0,
            InputHeight: input.1,
            OutputFrameRate: rate,
            OutputWidth: self.output.0,
            OutputHeight: self.output.1,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        // SAFETY: `content` outlives the call.
        unsafe { self.device.CreateVideoProcessorEnumerator(&content) }
    }

    fn prepare(&self, input: (u32, u32)) -> Result<Stage> {
        let enumerator = self.enumerator(input)?;
        let whole: RECT = PixelRect::new(0, 0, self.output.0 as i32, self.output.1 as i32).into();
        let black = D3D11_VIDEO_COLOR {
            Anonymous: D3D11_VIDEO_COLOR_0 {
                RGBA: D3D11_VIDEO_COLOR_RGBA {
                    R: 0.0,
                    G: 0.0,
                    B: 0.0,
                    A: 1.0,
                },
            },
        };
        // SAFETY: the processor belongs to this device; the rectangle and the color outlive the calls.
        let processor = unsafe {
            let processor = self.device.CreateVideoProcessor(&enumerator, 0)?;
            let context = &self.context;
            context.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            // No noise filter or "improved" color from the driver: the video shows what the screen showed.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            // Full-range sRGB in, BT.709 with video range out, as the file says.
            context.VideoProcessorSetStreamColorSpace1(
                &processor,
                0,
                DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
            );
            context.VideoProcessorSetOutputColorSpace1(
                &processor,
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
            );
            context.VideoProcessorSetOutputTargetRect(&processor, true, Some(&whole));
            context.VideoProcessorSetOutputBackgroundColor(&processor, false, &black);
            processor
        };
        Ok(Stage {
            input,
            enumerator,
            processor,
        })
    }

    fn input_view(
        &self,
        stage: &Stage,
        texture: &ID3D11Texture2D,
    ) -> Result<ID3D11VideoProcessorInputView> {
        let description = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: 0,
                },
            },
        };
        let mut view = None;
        // SAFETY: the texture belongs to this device; the description and the output outlive the call.
        unsafe {
            self.device.CreateVideoProcessorInputView(
                texture,
                &stage.enumerator,
                &description,
                Some(&mut view),
            )
        }?;
        view.ok_or_else(Error::empty)
    }

    fn output_view(
        &self,
        stage: &Stage,
        target: &Picture,
    ) -> Result<ID3D11VideoProcessorOutputView> {
        let description = if describe(&target.texture).ArraySize > 1 {
            D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2DARRAY,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2DArray: D3D11_TEX2D_ARRAY_VPOV {
                        MipSlice: 0,
                        FirstArraySlice: target.slice,
                        ArraySize: 1,
                    },
                },
            }
        } else {
            D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                },
            }
        };
        let mut view = None;
        // SAFETY: the texture belongs to this device; the description and the output outlive the call.
        unsafe {
            self.device.CreateVideoProcessorOutputView(
                &target.texture,
                &stage.enumerator,
                &description,
                Some(&mut view),
            )
        }?;
        view.ok_or_else(Error::empty)
    }
}

pub(crate) fn describe(texture: &ID3D11Texture2D) -> D3D11_TEXTURE2D_DESC {
    let mut description = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: a live texture; the output outlives the call.
    unsafe { texture.GetDesc(&mut description) };
    description
}
