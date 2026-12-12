using Glaze.Core;

namespace Glaze.App.Setup;

/// <summary>A page of the setup window: it draws one state, and is redrawn whenever the state changes.</summary>
internal interface ISetupPage
{
    void Refresh(SetupState state);
}
