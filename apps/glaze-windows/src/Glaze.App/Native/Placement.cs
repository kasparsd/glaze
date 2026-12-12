using Windows.Graphics;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.HiDpi;

namespace Glaze.App.Native;

/// <summary>Where a tray flyout goes: next to the icon, inside the work area, on the taskbar's side.</summary>
internal static class Placement
{
    /// <summary>Windows' own flyouts sit 12 effective pixels off the taskbar and the screen edge.</summary>
    const double GapDip = 12;

    public static (RectInt32 Monitor, RectInt32 Work, double Scale) MonitorAt(RectInt32 r)
    {
        var rect = new RECT { left = r.X, top = r.Y, right = r.X + r.Width, bottom = r.Y + r.Height };
        var mon = PInvoke.MonitorFromRect(in rect, MONITOR_FROM_FLAGS.MONITOR_DEFAULTTONEAREST);
        var info = new MONITORINFO { cbSize = (uint)System.Runtime.CompilerServices.Unsafe.SizeOf<MONITORINFO>() };
        PInvoke.GetMonitorInfo(mon, ref info);
        PInvoke.GetDpiForMonitor(mon, MONITOR_DPI_TYPE.MDT_EFFECTIVE_DPI, out var dpi, out _);
        return (ToRect(info.rcMonitor), ToRect(info.rcWork), dpi / 96.0);
    }

    static RectInt32 ToRect(RECT r) => new(r.left, r.top, r.right - r.left, r.bottom - r.top);

    /// <summary>Top-left corner for a flyout of <paramref name="size"/> pixels beside the icon.</summary>
    public static PointInt32 Flyout(RectInt32 icon, SizeInt32 size)
    {
        var (mon, work, scale) = MonitorAt(icon);
        var gap = (int)Math.Round(GapDip * scale);
        int cx = icon.X + icon.Width / 2, cy = icon.Y + icon.Height / 2;

        // The taskbar is the side where the work area is smaller than the monitor; with auto-hide
        // (no difference) take the side nearest the icon.
        var left = work.X - mon.X; var top = work.Y - mon.Y;
        var right = (mon.X + mon.Width) - (work.X + work.Width); var bottom = (mon.Y + mon.Height) - (work.Y + work.Height);
        var edge = Math.Max(Math.Max(left, top), Math.Max(right, bottom)) > 0
            ? (bottom >= Math.Max(left, Math.Max(top, right)) ? 'B' : top >= Math.Max(left, right) ? 'T' : left >= right ? 'L' : 'R')
            : NearestEdge(mon, cx, cy);

        int x, y;
        switch (edge)
        {
            case 'L': x = work.X + gap; y = cy - size.Height / 2; break;
            case 'R': x = work.X + work.Width - size.Width - gap; y = cy - size.Height / 2; break;
            case 'T': x = cx - size.Width / 2; y = work.Y + gap; break;
            default: x = cx - size.Width / 2; y = work.Y + work.Height - size.Height - gap; break;
        }
        x = Math.Clamp(x, work.X + gap, Math.Max(work.X + gap, work.X + work.Width - size.Width - gap));
        y = Math.Clamp(y, work.Y + gap, Math.Max(work.Y + gap, work.Y + work.Height - size.Height - gap));
        return new PointInt32(x, y);
    }

    static char NearestEdge(RectInt32 mon, int cx, int cy)
    {
        var d = new[] { ('L', cx - mon.X), ('R', mon.X + mon.Width - cx), ('T', cy - mon.Y), ('B', mon.Y + mon.Height - cy) };
        return d.MinBy(t => t.Item2).Item1;
    }

    public static RectInt32 CursorRect()
    {
        PInvoke.GetCursorPos(out var p);
        return new RectInt32(p.X, p.Y, 1, 1);
    }
}
