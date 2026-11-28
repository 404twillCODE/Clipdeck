using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json.Nodes;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using System.Windows.Media.Animation;
namespace OBSFileSorter;
public partial class MainWindow:Window {
    [DllImport("dwmapi.dll")]static extern int DwmSetWindowAttribute(IntPtr hwnd,int attribute,ref int value,int size);
    readonly SettingsModel model;Process? backend;bool closing,allowClose,busy,ready,hasPreview,savedAutoDelete,savedDeleteFolders,setupPreviewPending;double delayUntil;
    readonly DispatcherTimer timer=new(){Interval=TimeSpan.FromSeconds(1)};
    readonly bool renderOnly;
    public MainWindow(JsonObject? settings=null,bool renderOnly=false){
        this.renderOnly=renderOnly;
        InitializeComponent();Width=Math.Min(1280,SystemParameters.WorkArea.Width);Height=Math.Min(820,SystemParameters.WorkArea.Height);
        SourceInitialized+=(_,_)=>{int corner=2;DwmSetWindowAttribute(new System.Windows.Interop.WindowInteropHelper(this).Handle,33,ref corner,sizeof(int));int dark=1;DwmSetWindowAttribute(new System.Windows.Interop.WindowInteropHelper(this).Handle,20,ref dark,sizeof(int));};
        StateChanged+=(_,_)=>MaximizeButton.Content=WindowState==WindowState.Maximized?"\uE923":"\uE922";
        model=new SettingsModel(settings??SettingsStore.Load(App.DataFolder));DataContext=model;savedAutoDelete=model.AutoDelete;savedDeleteFolders=model.DeleteFolders;
        SetupGuide.Cancelled+=()=>SetupGuide.Visibility=Visibility.Collapsed;
        SetupGuide.Completed+=FinishSetup;
        RuleGuide.Cancelled+=()=>RuleGuide.Visibility=Visibility.Collapsed;
        RuleGuide.Completed+=ApplyRule;
        if(!renderOnly&&model.NeedsSetup)StartSetup();
        try{Icon=BitmapFrame.Create(new Uri("pack://application:,,,/Assets/App.ico"));}catch{}
        model.Edited+=()=>{SavedText.Text="Unsaved changes";hasPreview=false;PlanSummary.Text="Settings changed · review again to see the latest destinations.";UpdateActions();};
        Loaded+=(_,_)=>{if(renderOnly)return;if(App.Preview){StatusText.Text="Design preview · file operations are disabled";ready=true;}else StartBackend();UpdateActions();};Closing+=CloseApp;
        timer.Tick+=(_,_)=>{if(delayUntil>0){double n=Math.Ceiling(delayUntil-DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()/1000.0);if(n>0)StatusText.Text=$"Sorting in {n:0} seconds…";else{delayUntil=0;StatusText.Text="Sorting…";}}};if(!renderOnly)timer.Start();
    }
    internal void UpdateActions(){
        SortButton.Content=busy?"Working…":WorkflowAction.Label(model.NeedsSetup,hasPreview,model.Plan);
        SortButton.IsEnabled=!busy&&(ready||renderOnly||model.NeedsSetup)&&(model.NeedsSetup||!hasPreview||model.Plan.Any(r=>r.Action!="Skip"));
        PreviewButton.Content="Refresh preview";PreviewButton.Visibility=hasPreview?Visibility.Visible:Visibility.Collapsed;
        WorkflowHint.Text=model.NeedsSetup?"Start with Quick setup to choose your folders and a starter layout.":hasPreview?"Check the list, then use the highlighted button to apply these actions.":"Review files to see their categories and destinations. Reviewing changes nothing.";
    }
    internal void MarkReviewReady(){hasPreview=true;UpdateActions();}
    void QueueSelectionChanged(object sender,SelectionChangedEventArgs e){if(((DataGrid)sender).SelectedItem is PlanRow row)WorkflowHint.Text=string.IsNullOrWhiteSpace(row.Reason)?row.Destination:row.Reason;}
    void MinimizeWindow(object sender,RoutedEventArgs e)=>SystemCommands.MinimizeWindow(this);
    void MaximizeWindow(object sender,RoutedEventArgs e){if(WindowState==WindowState.Maximized)SystemCommands.RestoreWindow(this);else SystemCommands.MaximizeWindow(this);}
    void CloseWindow(object sender,RoutedEventArgs e)=>Close();
    void Navigate(object sender,RoutedEventArgs e)=>ShowPage(((Button)sender).Tag.ToString()!);
    internal void ShowPage(string page){
        foreach(var p in new[]{(OverviewNav,OverviewView,"Overview"),(SetupNav,SetupView,"Setup"),(RulesNav,RulesView,"Rules"),(PreviewNav,PreviewView,"Preview"),(CleanupNav,CleanupView,"Cleanup"),(ActivityNav,ActivityView,"Activity"),(HelpNav,HelpView,"Help")}){p.Item2.Visibility=p.Item3==page?Visibility.Visible:Visibility.Collapsed;p.Item1.Background=(Brush)new BrushConverter().ConvertFromString(p.Item3==page?"#302C45":"Transparent")!;p.Item1.BorderBrush=p.Item3==page?new SolidColorBrush(Color.FromRgb(168,154,255)):Brushes.Transparent;}
        if(!renderOnly)EditorArea.BeginAnimation(OpacityProperty,new DoubleAnimation(0.3,1,TimeSpan.FromMilliseconds(150)));
        PageTitle.Text=page switch{"Overview"=>"Workspace","Setup"=>"Sources & output","Rules"=>"Sorting rules","Preview"=>"File preview","Cleanup"=>"Cleanup","Help"=>"Help & shortcuts",_=>"Activity"};
        PageSubtitle.Text=page switch{"Overview"=>"Recordings, rules, and destinations.","Setup"=>"Folders, video formats, and naming.","Rules"=>"Route files by name, in priority order.","Preview"=>"Check destinations before applying your rules.","Cleanup"=>"Optional retention rules for your library.","Help"=>"A quick guide to your recording library.",_=>"Sorting events and engine messages."};
    }
    void StartBackend(){try{
        string root=AppContext.BaseDirectory;var info=new ProcessStartInfo(Path.Combine(root,"runtime","python.exe")){WorkingDirectory=root,UseShellExecute=false,CreateNoWindow=true,RedirectStandardInput=true,RedirectStandardOutput=true,RedirectStandardError=true,StandardOutputEncoding=Encoding.UTF8,StandardErrorEncoding=Encoding.UTF8,StandardInputEncoding=new UTF8Encoding(false)};info.ArgumentList.Add(Path.Combine(root,"engine","backend.py"));
        backend=new Process{StartInfo=info,EnableRaisingEvents=true};backend.OutputDataReceived+=(_,e)=>{if(e.Data!=null)Dispatcher.BeginInvoke(()=>HandleEvent(e.Data));};backend.ErrorDataReceived+=(_,e)=>{if(!string.IsNullOrWhiteSpace(e.Data))Dispatcher.BeginInvoke(()=>AddActivity("Engine: "+e.Data));};backend.Exited+=(_,_)=>Dispatcher.BeginInvoke(()=>{if(!closing){ready=false;SortButton.IsEnabled=false;PreviewButton.IsEnabled=false;StatusText.Text="Processing engine stopped. Reopen the app to reconnect.";}});backend.Start();backend.BeginOutputReadLine();backend.BeginErrorReadLine();
    }catch(Exception ex){StatusText.Text="Could not start the processing engine.";AddActivity(ex.Message);SortButton.IsEnabled=false;PreviewButton.IsEnabled=false;}}
    void HandleEvent(string line){try{
        var v=JsonNode.Parse(line)!;switch(v["type"]?.ToString()){
        case "ready":ready=true;StatusText.Text="Ready · review files before sorting";AddActivity("Sorter ready. Custom rules and saved folders are loaded.");break;
        case "snapshot":model.Pending=v["pending"]!.ToString();MonitorBadge.Text=v["source_available"]!.GetValue<bool>()?"Source available":"No source selected";break;
        case "activity":AddActivity(v["message"]!.ToString());break;
        case "status":delayUntil=0;StatusText.Text=v["message"]!.ToString();AddActivity(StatusText.Text);hasPreview=false;break;
        case "notice":StatusText.Text=v["message"]!.ToString();AddActivity(StatusText.Text);break;
        case "busy":busy=v["value"]!.GetValue<bool>();SortButton.IsEnabled=!busy;PreviewButton.IsEnabled=!busy;EditorArea.IsEnabled=!busy;Progress.Visibility=busy?Visibility.Visible:Visibility.Collapsed;if(!busy&&setupPreviewPending){setupPreviewPending=false;PreviewFiles(this,new RoutedEventArgs());}break;
        case "delay":delayUntil=v["until"]!.GetValue<double>();StatusText.Text="Sorting in 5 seconds…";break;
        case "saved":SettingsStore.Remember(App.DataFolder,model.Validated());SavedText.Text="Settings saved";savedAutoDelete=model.AutoDelete;savedDeleteFolders=model.DeleteFolders;break;
        case "plan":model.Plan.Clear();foreach(var r in v["rows"]!.AsArray())model.Plan.Add(new(r!["filename"]!.ToString(),r["category"]!.ToString(),r["destination"]!.ToString(),r["action"]!.ToString(),r["reason"]!.ToString()));hasPreview=true;PlanSummary.Text=$"{model.Plan.Count} files · {model.Plan.Count(r=>r.Action=="Move")} move · {model.Plan.Count(r=>r.Action=="Copy")} copy · {model.Plan.Count(r=>r.Action=="Delete")} delete · {model.Plan.Count(r=>r.Action=="Skip")} skip";StatusText.Text="Review ready · no files changed";ShowPage("Overview");break;
        }
        UpdateActions();
    }catch{AddActivity(line);}}
    void AddActivity(string message){model.Activity.Insert(0,new(DateTime.Now.ToString("HH:mm:ss"),message));while(model.Activity.Count>200)model.Activity.RemoveAt(model.Activity.Count-1);}
    void Send(string action,JsonObject? settings=null){
        if(App.Preview){StatusText.Text="Design preview only · no files or settings changed";return;}if(!ready||backend==null||backend.HasExited){MessageBox.Show(this,"The processing engine is not ready. Please reopen the app.","OBS File Sorter");return;}if(busy)return;
        if(action=="save"&&((model.AutoDelete&&!savedAutoDelete)||(model.DeleteFolders&&!savedDeleteFolders))&&MessageBox.Show(this,"You are enabling permanent cleanup. Short-recording cleanup runs during sorting. Old date folders and everything inside them can be deleted in the background every 30 seconds. Save these cleanup settings?","Enable cleanup",MessageBoxButton.YesNo,MessageBoxImage.Warning)!=MessageBoxResult.Yes)return;
        var command=new JsonObject{["action"]=action};if(settings!=null)command["settings"]=settings;backend.StandardInput.WriteLine(command.ToJsonString());backend.StandardInput.Flush();
    }
    void SaveSettings(object sender,RoutedEventArgs e){try{Send("save",model.Validated());}catch(ArgumentException ex){MessageBox.Show(this,ex.Message,"Check settings");}}
    void PreviewFiles(object sender,RoutedEventArgs e){if(model.NeedsSetup){StartSetup();return;}try{hasPreview=false;Send("preview",model.Validated(true));}catch(ArgumentException ex){MessageBox.Show(this,ex.Message,"Check setup");StartSetup();}}
    void SortClips(object sender,RoutedEventArgs e){try{if(!hasPreview){PreviewFiles(sender,e);return;}if(model.AutoDelete||model.DeleteFolders){if(MessageBox.Show(this,"Cleanup is enabled. Short recordings and/or old date folders can be permanently deleted according to your saved thresholds. Continue?","Sort with cleanup",MessageBoxButton.YesNo,MessageBoxImage.Warning)!=MessageBoxResult.Yes)return;}Send("sort",model.Validated(true));}catch(ArgumentException ex){MessageBox.Show(this,ex.Message,"Check setup");}}
    void BrowseFolder(object sender,RoutedEventArgs e){var b=(Button)sender;var r=b.DataContext as RuleModel;string initial=r?.Destination??(b.Tag?.ToString()=="source"?model.SourceFolder:model.VaultFolder);var dialog=new Microsoft.Win32.OpenFolderDialog{Title="Choose a folder"};if(Directory.Exists(initial))dialog.InitialDirectory=initial;if(dialog.ShowDialog(this)==true){if(r!=null)r.Destination=dialog.FolderName;else if(b.Tag?.ToString()=="source")model.SourceFolder=dialog.FolderName;else model.VaultFolder=dialog.FolderName;}}
    void OpenSetup(object sender,RoutedEventArgs e)=>StartSetup();
    internal void StartSetup(){SetupGuide.Start(model.SourceFolder,!model.NeedsSetup);SetupGuide.Visibility=Visibility.Visible;}
    void FinishSetup(SetupPlan draft){
        if(!ready||busy){SetupGuide.ErrorText.Text="The sorter is still connecting. Try again in a moment.";return;}
        model.ApplySetup(draft);SetupGuide.Visibility=Visibility.Collapsed;
        setupPreviewPending=true;Send("save",model.Validated());
    }
    void AddRuleAndShow(object sender,RoutedEventArgs e)=>AddRule(sender,e);
    void AddRule(object sender,RoutedEventArgs e){RuleGuide.Start(model.SourceFolder);RuleGuide.Visibility=Visibility.Visible;}
    void EditRule(object sender,RoutedEventArgs e){if(((Button)sender).DataContext is RuleModel rule){RuleGuide.Start(model.SourceFolder,rule);RuleGuide.Visibility=Visibility.Visible;}}
    void ApplyRule(RuleModel draft,RuleModel? original){
        if(string.IsNullOrWhiteSpace(draft.Keywords)&&model.Rules.Any(r=>r!=original&&r.Enabled&&string.IsNullOrWhiteSpace(r.Keywords))){RuleGuide.ShowError("You already have a catch-all rule. Edit that rule, or use keywords for this category.");return;}
        int previous=original==null?-1:model.Rules.IndexOf(original);
        if(original!=null)model.Rules.Remove(original);
        int fallback=model.Rules.ToList().FindIndex(r=>string.IsNullOrWhiteSpace(r.Keywords));
        int index=string.IsNullOrWhiteSpace(draft.Keywords)?-1:previous>=0?Math.Min(previous,fallback>=0?fallback:model.Rules.Count):fallback;
        model.Add(draft,index);RuleGuide.Visibility=Visibility.Collapsed;ShowPage("Rules");
        StatusText.Text="Rule applied · save settings to keep your changes";
    }
    void RemoveRule(object sender,RoutedEventArgs e){if(((Button)sender).DataContext is RuleModel r)model.Rules.Remove(r);}
    void MoveRule(object sender,RoutedEventArgs e){if(((Button)sender).DataContext is not RuleModel r)return;int i=model.Rules.IndexOf(r),next=i+(((Button)sender).Tag.ToString()=="up"?-1:1);if(next<0||next>=model.Rules.Count)return;if((string.IsNullOrWhiteSpace(r.Keywords)&&next<i)||(string.IsNullOrWhiteSpace(model.Rules[next].Keywords)&&next>i)){StatusText.Text="Keep the catch-all rule at the bottom, after keyword rules.";return;}model.Rules.Move(i,next);}
    void OpenLog(object sender,RoutedEventArgs e){string file=Path.Combine(App.DataFolder,"obs_sorter.log");if(File.Exists(file))Process.Start(new ProcessStartInfo("notepad.exe"){ArgumentList={file},UseShellExecute=true});}
    async void CloseApp(object? sender,CancelEventArgs e){if(allowClose)return;if(backend==null||backend.HasExited){timer.Stop();return;}e.Cancel=true;if(closing)return;closing=true;SortButton.IsEnabled=false;StatusText.Text="Closing · finishing any active file operation…";try{backend.StandardInput.WriteLine("{\"action\":\"shutdown\"}");backend.StandardInput.Flush();await backend.WaitForExitAsync();}catch{}allowClose=true;timer.Stop();Close();}
}
