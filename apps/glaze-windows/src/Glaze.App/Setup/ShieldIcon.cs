using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.Shell;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Glaze.App.Setup;

/// <summary>
/// The UAC shield: Windows' own stock icon (SIID_SHIELD), so the button carries exactly the symbol every
/// other "this will ask for permission" button does, in the user's theme and Windows version. Guidance:
/// https://learn.microsoft.com/en-us/windows/win32/uxguide/winenv-uac (Windows draws it for classic
/// buttons through BCM_SETSHIELD; WinUI has no such property, so the image is shown beside the label).
/// Falls back to nothing: the text next to the button still says Windows will ask.
/// </summary>
internal static unsafe class ShieldIcon
{
    static ImageSource? s_icon;
    static bool s_tried;

    public static ImageSource? Get()
    {
        if (s_tried) return s_icon;
        s_tried = true;
        try { s_icon = Load(); } catch (Exception e) { Diag.Log($"shield icon failed: {e.Message}"); }
        return s_icon;
    }

    static ImageSource? Load()
    {
        var info = new SHSTOCKICONINFO { cbSize = (uint)sizeof(SHSTOCKICONINFO) };
        if (PInvoke.SHGetStockIconInfo(SHSTOCKICONID.SIID_SHIELD, SHGSI_FLAGS.SHGSI_ICON, ref info).Failed) return null;
        try
        {
            if (!PInvoke.GetIconInfo(info.hIcon, out var ii)) return null;
            try
            {
                BITMAP bm = default;
                PInvoke.GetObject(ii.hbmColor, sizeof(BITMAP), &bm);
                int w = bm.bmWidth, h = bm.bmHeight;
                var bytes = new byte[w * h * 4];
                var bmi = new BITMAPINFO();
                bmi.bmiHeader.biSize = (uint)sizeof(BITMAPINFOHEADER);
                bmi.bmiHeader.biWidth = w;
                bmi.bmiHeader.biHeight = -h; // top-down
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                var dc = PInvoke.GetDC(HWND.Null);
                int rows;
                fixed (byte* p = bytes) rows = PInvoke.GetDIBits(dc, ii.hbmColor, 0, (uint)h, p, &bmi, DIB_USAGE.DIB_RGB_COLORS);
                PInvoke.ReleaseDC(HWND.Null, dc);
                if (rows == 0) return null;
                // WriteableBitmap wants premultiplied BGRA.
                for (var i = 0; i < bytes.Length; i += 4)
                {
                    var a = bytes[i + 3];
                    bytes[i] = (byte)(bytes[i] * a / 255);
                    bytes[i + 1] = (byte)(bytes[i + 1] * a / 255);
                    bytes[i + 2] = (byte)(bytes[i + 2] * a / 255);
                }
                var bmp = new WriteableBitmap(w, h);
                using var s = bmp.PixelBuffer.AsStream();
                s.Write(bytes, 0, bytes.Length);
                bmp.Invalidate();
                return bmp;
            }
            finally
            {
                PInvoke.DeleteObject(ii.hbmColor);
                PInvoke.DeleteObject(ii.hbmMask);
            }
        }
        finally { PInvoke.DestroyIcon(info.hIcon); }
    }
}
