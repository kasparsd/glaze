using System.Diagnostics;

namespace Glaze.App;

/// <summary>Debug-build trace to %TEMP%\glaze-app.log, for checking placement in the VM.</summary>
internal static class Diag
{
    [Conditional("DEBUG")]
    public static void Log(string message) =>
        File.AppendAllText(Path.Combine(Path.GetTempPath(), "glaze-app.log"), $"{DateTime.Now:HH:mm:ss.fff} {message}{Environment.NewLine}");
}
