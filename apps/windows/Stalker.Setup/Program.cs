using Microsoft.UI.Xaml;
using Nu9ve.Stage;

namespace Stalker.Setup;

/// <summary>
/// <c>StalkerSetup.exe [--package x.msix] [--quiet] [--skin id] [--demo]</c>, también como <c>/quiet</c>. Instala el paquete
/// que lleva dentro, o el que tenga a un lado; sin ninguno, o con <c>--demo</c>, es una demostración que no escribe nada.
/// Los argumentos, el paquete, la instalación y los códigos de salida son de la suite (<see cref="StageSetup"/>); aquí van
/// los textos y el dibujo (<see cref="StalkerSetup"/>) y lo que hay que resolver antes de instalar (<see cref="Blocker"/>).
/// </summary>
public static class Program
{
    [STAThread]
    static int Main(string[] args)
    {
        WinRT.ComWrappersSupport.InitializeComWrappers();
        return StageSetup.Run(args, "StalkerSetup.exe", "stalker-*.msix", StalkerSetup.Spec, () => new App());
    }
}

public partial class App : Application
{
    public App() => InitializeComponent();

    protected override void OnLaunched(LaunchActivatedEventArgs args) => StageSetup.Open();
}
