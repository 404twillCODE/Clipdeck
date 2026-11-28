using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace OBSFileSorter;
internal static class Branding {
    public static void SaveIcon(string path){
        var sizes=new[]{16,24,32,48,64,128,256};var frames=new List<byte[]>();
        foreach(int size in sizes){
            var visual=new DrawingVisual();
            using(var dc=visual.RenderOpen()){
                dc.PushTransform(new ScaleTransform(size/64.0,size/64.0));
                dc.DrawDrawing(((DrawingImage)Application.Current.FindResource("BrandMark")).Drawing);
                dc.Pop();
            }
            var bitmap=new RenderTargetBitmap(size,size,96,96,PixelFormats.Pbgra32);bitmap.Render(visual);
            var encoder=new PngBitmapEncoder();encoder.Frames.Add(BitmapFrame.Create(bitmap));using var stream=new MemoryStream();encoder.Save(stream);frames.Add(stream.ToArray());
        }
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        using var output=new BinaryWriter(File.Create(path));output.Write((ushort)0);output.Write((ushort)1);output.Write((ushort)sizes.Length);
        int offset=6+sizes.Length*16;
        for(int i=0;i<sizes.Length;i++){int size=sizes[i];output.Write((byte)(size==256?0:size));output.Write((byte)(size==256?0:size));output.Write((byte)0);output.Write((byte)0);output.Write((ushort)1);output.Write((ushort)32);output.Write(frames[i].Length);output.Write(offset);offset+=frames[i].Length;}
        foreach(var frame in frames)output.Write(frame);
    }
}
