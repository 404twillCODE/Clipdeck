using System.IO;
using System.Threading;
using System.Windows;

namespace OBSFileSorter;
public partial class App:Application {
    private Mutex? instance;
    private System.Windows.Threading.DispatcherTimer? activation;
    public static string DataFolder=>Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),"OBS File Sorter");
    public static bool Preview;
    protected override void OnStartup(StartupEventArgs e){
        base.OnStartup(e);
        if(e.Args.Contains("--test-setup")){OnboardingChecks.Run();Shutdown();return;}
        if(e.Args.Contains("--render-check")){DesignPreview.Render(e.Args.Last());Shutdown();return;}
        Directory.CreateDirectory(DataFolder);
        if(e.Args.Contains("--make-icon")){Branding.SaveIcon(e.Args.Last());Shutdown();return;}
        Preview=e.Args.Contains("--preview");
        instance=new Mutex(true,"BEETOGLE.OBSFileSorter"+(Preview?".Preview":""),out bool first);
        if(!first){File.WriteAllText(Path.Combine(DataFolder,"show.request"),"");Shutdown();return;}
        MainWindow window;
        try{window=new MainWindow();MainWindow=window;window.Show();}
        catch(Exception ex){
            try{File.AppendAllText(Path.Combine(DataFolder,"startup-errors.log"),DateTimeOffset.Now+" "+ex+Environment.NewLine);}catch{}
            MessageBox.Show("OBS File Sorter could not open.\n\n"+ex.Message+"\n\nDetails: "+Path.Combine(DataFolder,"startup-errors.log"),"OBS File Sorter",MessageBoxButton.OK,MessageBoxImage.Error);
            Shutdown(1);return;
        }
        if(e.Args.Contains("--startup"))window.WindowState=WindowState.Minimized;
        activation=new System.Windows.Threading.DispatcherTimer{Interval=TimeSpan.FromMilliseconds(500)};
        activation.Tick+=(_,_)=>{string request=Path.Combine(DataFolder,"show.request");if(File.Exists(request)){File.Delete(request);window.WindowState=WindowState.Normal;window.Show();window.Activate();}};
        activation.Start();
    }
    protected override void OnExit(ExitEventArgs e){activation?.Stop();instance?.Dispose();base.OnExit(e);}
}
