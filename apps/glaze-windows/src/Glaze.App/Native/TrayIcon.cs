using System.Runtime.InteropServices;
using Windows.Graphics;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Shell;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Glaze.App.Native;

/// <summary>
/// The notification-area icon. WinUI has no control for it, so this is the Win32 API
/// (Shell_NotifyIcon, version 4) on a hidden message-only window that shares the UI thread's message
/// loop. Guidance: https://learn.microsoft.com/en-us/windows/win32/uxguide/winenv-notification
/// </summary>
internal sealed unsafe class TrayIcon : IDisposable
{
    const uint CallbackMessage = 0x8000 + 1;          // WM_APP + 1
    const uint WM_CONTEXTMENU = 0x007B, NIN_SELECT = 0x0400, NIN_KEYSELECT = 0x0401;
    const uint IconId = 1;
    const string ClassName = "GlazeTrayMessageWindow";

    static WNDPROC? s_proc;          // kept alive for the lifetime of the class registration
    static TrayIcon? s_instance;

    readonly HWND _hwnd;
    readonly uint _taskbarCreated;
    HICON _icon;
    string _tip;

    /// <summary>Left click or keyboard activation. The point is the click position in screen pixels.</summary>
    public event Action<PointInt32>? Select;
    public event Action<PointInt32>? ContextMenu;

    public TrayIcon(string tooltip, HICON icon)
    {
        _tip = tooltip;
        _icon = icon;
        s_instance = this;
        s_proc = WndProc;
        fixed (char* name = ClassName)
        {
            var wc = new WNDCLASSEXW
            {
                cbSize = (uint)Marshal.SizeOf<WNDCLASSEXW>(),
                lpfnWndProc = s_proc,
                hInstance = (HINSTANCE)PInvoke.GetModuleHandle((PCWSTR)null).Value,
                lpszClassName = name,
            };
            PInvoke.RegisterClassEx(in wc);
            _hwnd = PInvoke.CreateWindowEx(0, ClassName, "Glaze tray", 0, 0, 0, 0, 0, new HWND(-3) /* HWND_MESSAGE */, default, default, null);
        }
        _taskbarCreated = PInvoke.RegisterWindowMessage("TaskbarCreated");
        Add();
    }

    NOTIFYICONDATAW Data(NOTIFY_ICON_DATA_FLAGS flags)
    {
        var nid = new NOTIFYICONDATAW
        {
            cbSize = (uint)sizeof(NOTIFYICONDATAW),
            hWnd = _hwnd,
            uID = IconId,
            uFlags = flags,
            uCallbackMessage = CallbackMessage,
            hIcon = _icon,
        };
        var span = nid.szTip.AsSpan();
        var tip = _tip.Length > 127 ? _tip[..127] : _tip;
        tip.AsSpan().CopyTo(span);
        span[tip.Length] = '\0';
        return nid;
    }

    void Add()
    {
        var nid = Data(NOTIFY_ICON_DATA_FLAGS.NIF_MESSAGE | NOTIFY_ICON_DATA_FLAGS.NIF_ICON | NOTIFY_ICON_DATA_FLAGS.NIF_TIP | NOTIFY_ICON_DATA_FLAGS.NIF_SHOWTIP);
        PInvoke.Shell_NotifyIcon(NOTIFY_ICON_MESSAGE.NIM_ADD, in nid);
        nid.Anonymous.uVersion = 4; // NOTIFYICON_VERSION_4: click position in wParam, NIN_SELECT, WM_CONTEXTMENU
        PInvoke.Shell_NotifyIcon(NOTIFY_ICON_MESSAGE.NIM_SETVERSION, in nid);
    }

    /// <summary>Tooltip and icon change together when the status changes.</summary>
    public void Update(string tooltip, HICON icon)
    {
        var old = _icon;
        _tip = tooltip;
        _icon = icon;
        var nid = Data(NOTIFY_ICON_DATA_FLAGS.NIF_ICON | NOTIFY_ICON_DATA_FLAGS.NIF_TIP | NOTIFY_ICON_DATA_FLAGS.NIF_SHOWTIP);
        PInvoke.Shell_NotifyIcon(NOTIFY_ICON_MESSAGE.NIM_MODIFY, in nid);
        if (old != icon) PInvoke.DestroyIcon(old);
    }

    /// <summary>The icon's rectangle in screen pixels (the overflow button's, if the icon is hidden there).</summary>
    public bool TryGetRect(out RectInt32 rect)
    {
        var id = new NOTIFYICONIDENTIFIER { cbSize = (uint)sizeof(NOTIFYICONIDENTIFIER), hWnd = _hwnd, uID = IconId };
        if (PInvoke.Shell_NotifyIconGetRect(in id, out var r).Succeeded && r.right > r.left)
        {
            rect = new RectInt32(r.left, r.top, r.right - r.left, r.bottom - r.top);
            return true;
        }
        rect = default;
        return false;
    }

    static LRESULT WndProc(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam)
    {
        var self = s_instance;
        if (self is not null)
        {
            if (msg == CallbackMessage)
            {
                var point = new PointInt32((short)(nuint)wParam, (short)((nuint)wParam >> 16));
                switch ((uint)(nint)lParam & 0xFFFF)
                {
                    case NIN_SELECT or NIN_KEYSELECT: self.Select?.Invoke(point); break;
                    case WM_CONTEXTMENU: self.ContextMenu?.Invoke(point); break;
                }
                return default;
            }
            if (msg == self._taskbarCreated) { self.Add(); return default; } // Explorer restarted
        }
        return PInvoke.DefWindowProc(hwnd, msg, wParam, lParam);
    }

    public void Dispose()
    {
        var nid = Data(0);
        PInvoke.Shell_NotifyIcon(NOTIFY_ICON_MESSAGE.NIM_DELETE, in nid);
        PInvoke.DestroyIcon(_icon);
        PInvoke.DestroyWindow(_hwnd);
        s_instance = null;
    }
}
