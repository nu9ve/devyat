# Stalker.exe

| Carpeta | Qué tiene |
| --- | --- |
| `Program.cs`, `App.xaml*`, `AppServices.cs` | Arranque, instancia única, roles, y lo que comparten las ventanas |
| `Platform/` | Ícono del área de notificación, avisos, sonidos, enlaces, arranque con Windows, Explorador |
| `Panel/` | El panel del ícono |
| `Settings/` | Configuración: la ventana, y un archivo por página en `Settings/Pages/` |
| `Overlays/` | Región, recuadro de la cámara, tiempo y burbuja de nota |

Las ventanas propias que se ven mientras graba llevan `WDA_EXCLUDEFROMCAPTURE`: Windows.Graphics.Capture no permite excluir una app.
