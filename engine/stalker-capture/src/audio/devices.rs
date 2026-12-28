//! The inputs there are, the one a preset means, and what changes among the devices.

use super::AudioFormat;
use super::code::NO_MICROPHONE;
use super::com_object::notifier;
use super::format::Layout;
use crate::com::{self, failed};
use crate::{Error, Result, code};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{ERROR_NOT_FOUND, PROPERTYKEY};
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, EDataFlow, IMMDevice, IMMDeviceEnumerator, IMMNotificationClient,
    MMDeviceEnumerator, PKEY_AudioEngine_DeviceFormat, WAVEFORMATEX, eCapture, eConsole, eRender,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::HSTRING;

/// An input that is connected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioInput {
    /// What `microphoneDeviceID` stores. Windows keeps it for the same device on the same port.
    pub id: String,
    pub name: String,
    /// Its rate and channels in Windows, such as the 6 of a Komplete Audio 6. `None` when it does not say.
    pub format: Option<AudioFormat>,
}

/// The inputs of an instant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioInputs {
    /// Sorted by name.
    pub list: Vec<AudioInput>,
    pub default_id: Option<String>,
}

/// The input that something other than a recording uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chosen<'a> {
    pub input: &'a AudioInput,
    /// The one asked for is not there, and this is the system's.
    pub fell_back: bool,
}

impl AudioInputs {
    pub fn current() -> Result<Self> {
        let wrong = |error: windows::core::Error| {
            failed(code::CAPTURE, "No se pudieron leer los micrófonos", &error)
        };
        let enumerator = enumerator()?;
        let mut list = connected(&enumerator, eCapture).map_err(wrong)?;
        list.sort_by_cached_key(|input| (input.name.to_lowercase(), input.id.clone()));
        let default_id = default_device(&enumerator, eCapture)
            .and_then(|device| device.map(|device| id_of(&device)).transpose())
            .map_err(wrong)?;
        Ok(Self { list, default_id })
    }

    /// The system's input.
    pub fn default_input(&self) -> Option<&AudioInput> {
        let id = self.default_id.as_deref()?;
        self.list.iter().find(|input| input.id == id)
    }

    /// The input a recording uses. One that the preset names and is not connected is an error, never another
    /// one in silence.
    pub fn for_recording(&self, chosen: Option<&str>) -> Result<&AudioInput> {
        match chosen {
            Some(id) => self
                .list
                .iter()
                .find(|input| input.id == id)
                .ok_or_else(missing),
            None => self.default_input().ok_or_else(none),
        }
    }

    /// The input a voice note or the monitor uses: the one of the preset or, without it, the system's.
    pub fn or_default(&self, chosen: Option<&str>) -> Option<Chosen<'_>> {
        let found = chosen.and_then(|id| self.list.iter().find(|input| input.id == id));
        let input = found.or_else(|| self.default_input())?;
        Some(Chosen {
            input,
            fell_back: chosen.is_some() && found.is_none(),
        })
    }
}

pub(super) fn missing() -> Error {
    Error::new(
        NO_MICROPHONE,
        "El micrófono guardado no está conectado. Selecciona otro explícitamente.",
    )
}

pub(super) fn none() -> Error {
    Error::new(NO_MICROPHONE, "No hay micrófono conectado.")
}

/// Which input a capture follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputChoice {
    /// The system's, whichever it is at each moment.
    Default,
    /// Only this one: when it is disconnected, the capture waits for it.
    Device(String),
}

impl From<Option<&str>> for InputChoice {
    /// From the `microphoneDeviceID` of a preset.
    fn from(id: Option<&str>) -> Self {
        id.map_or(Self::Default, |id| Self::Device(id.to_owned()))
    }
}

/// A change among the devices, with the id of the device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceChange {
    /// An input or an output can be used now.
    Connected(String),
    /// Unplugged, disabled or removed. Windows can say it twice.
    Disconnected(String),
    /// `None` when there is none left.
    DefaultInput(Option<String>),
    DefaultOutput(Option<String>),
}

/// Tells each change until it is dropped.
pub struct DeviceWatcher {
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
}

// SAFETY: both objects are agile, and this only keeps them to unregister one from the other.
unsafe impl Send for DeviceWatcher {}
// SAFETY: as above; no method takes `&self`.
unsafe impl Sync for DeviceWatcher {}

impl DeviceWatcher {
    /// `on_change` is called from a thread of Windows. It must return at once, and must not drop this watcher.
    pub fn start(on_change: impl Fn(DeviceChange) + Send + Sync + 'static) -> Result<Self> {
        let enumerator = enumerator()?;
        let client = notifier(Box::new(on_change));
        // SAFETY: two live objects; `Drop` undoes it.
        unsafe { enumerator.RegisterEndpointNotificationCallback(&client) }.map_err(|error| {
            failed(
                code::CAPTURE,
                "Windows no avisa los cambios de dispositivos de audio",
                &error,
            )
        })?;
        Ok(Self { enumerator, client })
    }
}

impl Drop for DeviceWatcher {
    fn drop(&mut self) {
        // SAFETY: undoes the registration of `start`. After it, Windows makes no more calls.
        let _ = unsafe {
            self.enumerator
                .UnregisterEndpointNotificationCallback(&self.client)
        };
    }
}

pub(super) fn enumerator() -> Result<IMMDeviceEnumerator> {
    com::join_apartment()?;
    // SAFETY: COM is ready in this process.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(|error| {
        failed(
            code::CAPTURE,
            "Windows no dio acceso a los dispositivos de audio",
            &error,
        )
    })
}

/// The system's input or output. `None` when there is none.
pub(super) fn default_device(
    enumerator: &IMMDeviceEnumerator,
    flow: EDataFlow,
) -> windows::core::Result<Option<IMMDevice>> {
    // SAFETY: a live object.
    match unsafe { enumerator.GetDefaultAudioEndpoint(flow, eConsole) } {
        Ok(device) => Ok(Some(device)),
        Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) fn default_output(
    enumerator: &IMMDeviceEnumerator,
) -> windows::core::Result<Option<IMMDevice>> {
    default_device(enumerator, eRender)
}

/// The input of a choice, or `None` when it is not connected.
pub(super) fn find_input(
    enumerator: &IMMDeviceEnumerator,
    choice: &InputChoice,
) -> windows::core::Result<Option<IMMDevice>> {
    let id = match choice {
        InputChoice::Default => return default_device(enumerator, eCapture),
        InputChoice::Device(id) => HSTRING::from(id.as_str()),
    };
    // SAFETY: a live object and a string that outlives the call. An id that Windows does not know is an error.
    let Ok(device) = (unsafe { enumerator.GetDevice(&id) }) else {
        return Ok(None);
    };
    // SAFETY: a live device.
    let is_active = unsafe { device.GetState() }? == DEVICE_STATE_ACTIVE;
    Ok(is_active.then_some(device))
}

pub(super) fn id_of(device: &IMMDevice) -> windows::core::Result<String> {
    // SAFETY: a live device; the string is ours to free.
    unsafe { device.GetId().map(|id| com::take_string(id)) }.map(Option::unwrap_or_default)
}

/// The name Windows shows, such as «Micrófono (Komplete Audio 6)».
pub(super) fn name_of(device: &IMMDevice) -> String {
    property(device, &PKEY_Device_FriendlyName)
        .map(|name| name.to_string())
        .unwrap_or_default()
}

fn property(device: &IMMDevice, key: &PROPERTYKEY) -> windows::core::Result<PROPVARIANT> {
    // SAFETY: a live device, and a key that outlives the call.
    unsafe { device.OpenPropertyStore(STGM_READ)?.GetValue(key) }
}

fn connected(
    enumerator: &IMMDeviceEnumerator,
    flow: EDataFlow,
) -> windows::core::Result<Vec<AudioInput>> {
    // SAFETY: live objects, and an index below the count.
    unsafe {
        let devices = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        (0..devices.GetCount()?)
            .map(|index| describe(&devices.Item(index)?))
            .collect()
    }
}

pub(super) fn describe(device: &IMMDevice) -> windows::core::Result<AudioInput> {
    Ok(AudioInput {
        id: id_of(device)?,
        name: name_of(device),
        format: configured_format(device),
    })
}

/// The format set in the sound settings, read without opening the device.
fn configured_format(device: &IMMDevice) -> Option<AudioFormat> {
    let value = property(device, &PKEY_AudioEngine_DeviceFormat).ok()?;
    // SAFETY: the type says which field of the union is there; the bytes live as long as `value` and are at
    // least as many as the description says.
    unsafe {
        let content = &value.Anonymous.Anonymous;
        if content.vt != VT_BLOB {
            return None;
        }
        let blob = content.Anonymous.blob;
        let format = blob.pBlobData.cast::<WAVEFORMATEX>().cast_const();
        let basic = size_of::<WAVEFORMATEX>();
        if format.is_null() || (blob.cbSize as usize) < basic {
            return None;
        }
        let extra = usize::from(format.read_unaligned().cbSize);
        if (blob.cbSize as usize) < basic + extra {
            return None;
        }
        Layout::read(format).map(|layout| layout.format)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs the sound service of Windows. It opens nothing.
    #[test]
    #[ignore = "usa los dispositivos de audio"]
    fn the_inputs_of_this_machine() {
        let inputs = AudioInputs::current().unwrap();
        println!("{inputs:#?}");
        assert!(inputs.list.iter().all(|input| !input.id.is_empty()));
        assert_eq!(inputs.default_id.is_some(), !inputs.list.is_empty());
        drop(DeviceWatcher::start(|_| {}).unwrap());
    }
}
