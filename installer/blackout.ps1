# Makes target\blackout.vsf: Inno Setup's own dark look, with white where it's blue or green.
# Taken from the Inno Setup on this PC each time, because that file isn't ours to keep in the repository.
param([Parameter(Mandatory)] [string] $InnoSetup, [Parameter(Mandatory)] [string] $Output)
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.IO.Compression;
using System.Runtime.InteropServices;
using System.Text;

public static class Blackout
{
    const string Header = "VCL_STYLE 2.0";

    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr LoadLibraryExW(string file, IntPtr reserved, uint flags);
    [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern IntPtr FindResourceW(IntPtr module, string name, string type);
    [DllImport("kernel32")] static extern IntPtr LoadResource(IntPtr module, IntPtr resource);
    [DllImport("kernel32")] static extern IntPtr LockResource(IntPtr resource);
    [DllImport("kernel32")] static extern int SizeofResource(IntPtr module, IntPtr resource);

    public static void Make(string setup, string output)
    {
        byte[] style = Unpack(Find(setup));
        int changed = 0;
        foreach (string picture in new[] { "style.png", "style15x.png", "style20x.png" })
            changed += Recolor(style, picture);
        if (changed < 5000) throw new Exception("Only " + changed + " pixels of the dark look were blue; Inno Setup must have changed it.");
        // What's selected keeps its white text, so it becomes gray. The colors are blue, green, red.
        Replace(style, "FocusEffect", "$00FFFFFF");
        Replace(style, "clHighlight", "$00505050");
        File.WriteAllBytes(output, Pack(style));
    }

    static byte[] Find(string setup)
    {
        IntPtr module = LoadLibraryExW(setup, IntPtr.Zero, 0x22); // as data, nothing in it runs
        if (module == IntPtr.Zero) throw new Exception("Can't open " + setup);
        IntPtr resource = FindResourceW(module, "WINDOWSMODERNDARK", "VCLSTYLE");
        if (resource == IntPtr.Zero) throw new Exception("This Inno Setup has no dark look; 6.7 or later is needed.");
        byte[] data = new byte[SizeofResource(module, resource)];
        Marshal.Copy(LockResource(LoadResource(module, resource)), data, 0, data.Length);
        return data;
    }

    // The header, then zlib: two bytes, deflate, and a checksum.
    static byte[] Unpack(byte[] file)
    {
        if (Encoding.ASCII.GetString(file, 0, Header.Length) != Header) throw new Exception("The dark look has an unknown format.");
        int start = Header.Length + 2;
        using (var deflate = new DeflateStream(new MemoryStream(file, start, file.Length - start), CompressionMode.Decompress))
        using (var all = new MemoryStream())
        {
            deflate.CopyTo(all);
            return all.ToArray();
        }
    }

    static byte[] Pack(byte[] style)
    {
        using (var file = new MemoryStream())
        {
            file.Write(Encoding.ASCII.GetBytes(Header), 0, Header.Length);
            file.WriteByte(0x78);
            file.WriteByte(0x9C);
            using (var deflate = new DeflateStream(file, CompressionMode.Compress, true)) deflate.Write(style, 0, style.Length);
            uint a = 1, b = 0;
            foreach (byte x in style) { a = (a + x) % 65521; b = (b + a) % 65521; }
            uint sum = (b << 16) | a;
            for (int shift = 24; shift >= 0; shift -= 8) file.WriteByte((byte)(sum >> shift));
            return file.ToArray();
        }
    }

    // After its name: width, height, and blue, green, red and opacity for each pixel.
    static int Recolor(byte[] style, string picture)
    {
        int at = After(style, picture), width = BitConverter.ToInt32(style, at), height = BitConverter.ToInt32(style, at + 4);
        if (width < 1 || width > 5000 || height < 1 || height > 5000) throw new Exception(picture + " isn't where it should be.");
        int changed = 0, start = at + 8, end = start + width * height * 4;
        for (int i = start; i < end; i += 4)
        {
            int blue = style[i], green = style[i + 1], red = style[i + 2], most = Math.Max(blue, green);
            // Gray already, or the red of the close button.
            if (red >= most || most - Math.Min(red, Math.Min(blue, green)) < 12) continue;
            int gray = red * 10 < blue ? most * 80 / 208                              // behind white text
                : most - red > most / 2 || green > blue ? Math.Min(255, green > blue ? most * 255 / 198 : most) // the accent
                : (red * 30 + green * 59 + blue * 11) / 100;                          // a tint
            style[i] = style[i + 1] = style[i + 2] = (byte)Math.Min(gray, style[i + 3]);
            changed++;
        }
        return changed;
    }

    // Each color is stored as its name, a separator and a text, all with their lengths.
    static void Replace(byte[] style, string name, string color)
    {
        int at = After(style, name) + 6 + 4;
        if (Encoding.Unicode.GetString(style, at, 6) != "$00") throw new Exception("The color " + name + " isn't where it should be.");
        Encoding.Unicode.GetBytes(color).CopyTo(style, at);
    }

    static int After(byte[] style, string name)
    {
        byte[] text = Encoding.Unicode.GetBytes(name), wanted = new byte[text.Length + 4];
        BitConverter.GetBytes(name.Length).CopyTo(wanted, 0);
        text.CopyTo(wanted, 4);
        for (int i = 0; i + wanted.Length < style.Length; i++)
        {
            int n = 0;
            while (n < wanted.Length && style[i + n] == wanted[n]) n++;
            if (n == wanted.Length) return i + n;
        }
        throw new Exception("The dark look has no " + name + ".");
    }
}
'@

[Blackout]::Make((Join-Path $InnoSetup 'SetupCustomStyle.e32'), $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output))
