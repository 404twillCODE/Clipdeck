using System.IO;
using System.Text.Json.Nodes;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace OBSFileSorter;

// Renders in memory without showing a window, starting the engine, or reading user settings.
internal static class DesignPreview {
    internal static void Render(string directory) {
        Directory.CreateDirectory(directory);
        var config = JsonNode.Parse("""
            {"source_folder":"D:\\Recordings\\Incoming","extensions":"mp4, mkv",
            "vault_destination_folder":"","vault_categories":"Favorites",
            "date_folders":true,"keep_names":true,"copy_files":false,
            "auto_delete":false,"auto_delete_folders":false,
            "delete_length_minutes":7,"delete_length_days":14,
            "rules":[
              {"name":"Vertical clips","keywords":"backtrack, vertical","destination":"D:\\Clips\\Vertical","enabled":true},
              {"name":"Highlights","keywords":"replay, highlight","destination":"D:\\Clips\\Highlights","enabled":true},
              {"name":"Recordings","keywords":"","destination":"D:\\Recordings\\Sessions","enabled":true}]}
            """)!.AsObject();
        var window = new MainWindow(config, renderOnly:true);
        var model = (SettingsModel)window.DataContext;
        model.Pending="6";
        string[] files=["Replay — final round.mp4","Backtrack — overtime.mp4","Recording — evening session.mkv","Replay — perfect timing.mp4","Vertical — quick highlight.mp4","Recording — warmup.mkv"];
        foreach(var file in files) {
            string category=file.StartsWith("Replay")?"Highlights":file.StartsWith("Recording")?"Recordings":"Vertical clips";
            model.Plan.Add(new(file,category,@"D:\Clips\"+category+@"\2026-10-27\"+file,"Move",""));
        }
        model.Activity.Add(new("19:42:08","Preview complete · 6 recordings ready to organize"));
        model.Activity.Add(new("19:42:07","Source connected · Incoming"));
        model.Activity.Add(new("19:42:07","Loaded 3 sorting rules"));
        window.MarkReviewReady();
        window.MonitorBadge.Text="Source connected";
        window.StatusText.Text="Ready · 6 files in source";
        window.PlanSummary.Text="6 files · 6 move · 0 copy · 0 delete · 0 skip";
        foreach(string page in new[]{"Overview","Rules","Setup","Preview","Cleanup","Activity","Help"}) {
            window.ShowPage(page);
            Save(window,directory,page,1280,820);
        }
        window.ShowPage("Rules");
        Save(window,directory,"Rules-compact",1080,680);
        model.Plan.Clear();
        window.ShowPage("Overview");
        Save(window,directory,"Empty",1280,820);
        window.StartSetup();
        window.SetupGuide.Draft.Library=@"E:\Organized videos";
        Save(window,directory,"Setup-1-folders",1280,820);
        window.SetupGuide.Pick("obs");window.SetupGuide.ShowStep(1);
        Save(window,directory,"Setup-2-rules",1280,820);
        window.SetupGuide.ShowStep(2);
        Save(window,directory,"Setup-3-review",1280,820);
        Save(window,directory,"Setup-review-compact",1080,680);
        window.SetupGuide.Visibility=Visibility.Collapsed;
        window.RuleGuide.Start(@"D:\Recordings\Incoming");
        window.RuleGuide.Draft.Name="Highlights";
        window.RuleGuide.Draft.Destination=@"E:\Organized videos\Highlights";
        window.RuleGuide.Visibility=Visibility.Visible;
        Save(window,directory,"Rule-editor",1280,820);
    }

    static void Save(MainWindow window,string directory,string name,int width,int height) {
        var content=(FrameworkElement)window.Content;
        if(content is System.Windows.Controls.Panel panel)panel.Background=window.Background;
        content.Width=width;content.Height=height;
        content.Measure(new Size(width,height));
        content.Arrange(new Rect(0,0,width,height));
        content.UpdateLayout();
        window.Dispatcher.Invoke(()=>{},System.Windows.Threading.DispatcherPriority.ApplicationIdle);
        content.UpdateLayout();
        SettleSwitches(content);
        window.Dispatcher.Invoke(()=>{},System.Windows.Threading.DispatcherPriority.ApplicationIdle);
        SettleSwitches(content);
        content.UpdateLayout();
        var bitmap=new RenderTargetBitmap(width,height,96,96,PixelFormats.Pbgra32);
        bitmap.Render(content);
        var encoder=new PngBitmapEncoder();encoder.Frames.Add(BitmapFrame.Create(bitmap));
        using var output=File.Create(Path.Combine(directory,name+".png"));encoder.Save(output);
    }

    static void SettleSwitches(DependencyObject parent) {
        if(parent is System.Windows.Controls.CheckBox check) {
            check.ApplyTemplate();
            if(check.Template.FindName("Knob",check) is FrameworkElement knob)
                knob.BeginAnimation(FrameworkElement.MarginProperty,new System.Windows.Media.Animation.ThicknessAnimation(check.IsChecked==true?new Thickness(14,0,0,0):new Thickness(2,0,0,0),TimeSpan.Zero));
        }
        for(int i=0;i<VisualTreeHelper.GetChildrenCount(parent);i++)
            SettleSwitches(VisualTreeHelper.GetChild(parent,i));
    }
}
