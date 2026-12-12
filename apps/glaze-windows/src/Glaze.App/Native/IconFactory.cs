using Glaze.Core;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Glaze.App.Native;

/// <summary>
/// Placeholder notification-area icon: a status-coloured disc with a check (ok, working) or an
/// exclamation mark (everything else), computed in code so the scaffold needs no .ico asset.
/// Replace with the Glaze mark once there is a designed icon set (16, 20, 24, 32 px, light and dark).
/// </summary>
internal static unsafe class IconFactory
{
    public static HICON Create(Tone tone, int size)
    {
        var (r, g, b) = tone switch
        {
            Tone.Ok => (16, 137, 62),
            Tone.Working => (0, 120, 212),
            Tone.Warning => (196, 128, 0),
            Tone.Error => (196, 43, 28),
            _ => (110, 110, 110),
        };
        var check = tone is Tone.Ok or Tone.Working;

        var bmi = new BITMAPINFO();
        bmi.bmiHeader.biSize = (uint)sizeof(BITMAPINFOHEADER);
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        var dc = PInvoke.GetDC(HWND.Null);
        void* bits;
        var color = PInvoke.CreateDIBSection(dc, &bmi, DIB_USAGE.DIB_RGB_COLORS, &bits, HANDLE.Null, 0);
        PInvoke.ReleaseDC(HWND.Null, dc);
        var mask = PInvoke.CreateBitmap(size, size, 1, 1, null);

        var px = (uint*)bits;
        for (var y = 0; y < size; y++)
        {
            for (var x = 0; x < size; x++)
            {
                double u = (x + 0.5) / size, v = (y + 0.5) / size;
                var disc = Coverage(0.47 - Math.Sqrt((u - 0.5) * (u - 0.5) + (v - 0.5) * (v - 0.5)), size);
                double mark = check
                    ? Math.Max(Coverage(0.065 - SegmentDistance(u, v, 0.28, 0.52, 0.44, 0.67), size), Coverage(0.065 - SegmentDistance(u, v, 0.44, 0.67, 0.74, 0.35), size))
                    : Math.Max(Coverage(0.065 - SegmentDistance(u, v, 0.5, 0.25, 0.5, 0.56), size),
                               Coverage(0.085 - Math.Sqrt((u - 0.5) * (u - 0.5) + (v - 0.73) * (v - 0.73)), size));
                var a = disc;
                var rr = r * (1 - mark) + 255 * mark;
                var gg = g * (1 - mark) + 255 * mark;
                var bb = b * (1 - mark) + 255 * mark;
                px[y * size + x] = ((uint)(a * 255) << 24) | ((uint)(rr * a) << 16) | ((uint)(gg * a) << 8) | (uint)(bb * a); // premultiplied
            }
        }

        var info = new ICONINFO { fIcon = true, hbmMask = mask, hbmColor = color };
        var icon = PInvoke.CreateIconIndirect(info);
        PInvoke.DeleteObject(color);
        PInvoke.DeleteObject(mask);
        return icon;
    }

    static double Coverage(double signedDistance, int size) => Math.Clamp(signedDistance * size + 0.5, 0, 1);

    static double SegmentDistance(double px, double py, double ax, double ay, double bx, double by)
    {
        double dx = bx - ax, dy = by - ay;
        var t = Math.Clamp(((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy), 0, 1);
        double cx = ax + t * dx - px, cy = ay + t * dy - py;
        return Math.Sqrt(cx * cx + cy * cy);
    }
}
