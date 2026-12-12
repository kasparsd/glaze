using Microsoft.UI.Xaml.Controls;

namespace Glaze.App.Settings;

public sealed partial class RestorePage : Page
{
    public string[] Trail { get; } = ["Backed-up files", "Documents", "Writing"];

    public RestorePage() => InitializeComponent();
}
