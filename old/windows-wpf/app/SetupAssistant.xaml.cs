using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace OBSFileSorter;
public partial class SetupAssistant : UserControl {
    public SetupPlan Draft {get;}=new();
    public event Action<SetupPlan>? Completed;
    public event Action? Cancelled;
    int step;
    public SetupAssistant(){InitializeComponent();DataContext=Draft;Draft.PropertyChanged+=(_,_)=>ErrorText.Text="";}
    public void Start(string source="",bool replacing=false) {ExistingSetupNotice.Visibility=replacing?Visibility.Visible:Visibility.Collapsed;Draft.Source=source;Draft.Library="";Draft.Preset="simple";Draft.CopyFiles=true;ShowStep(0);Pick("simple");}
    public void ShowStep(int value){
        step=value;ErrorText.Text="";
        FoldersStep.Visibility=step==0?Visibility.Visible:Visibility.Collapsed;
        RulesStep.Visibility=step==1?Visibility.Visible:Visibility.Collapsed;
        ReviewStep.Visibility=step==2?Visibility.Visible:Visibility.Collapsed;
        StepTitle.Text=step switch{0=>"Where do your recordings go?",1=>"Choose a starting point.",_=>"You’re ready to preview."};
        StepCaption.Text=step switch{0=>"Pick two folders. We’ll handle the subfolders for you.",1=>"Start simple, or separate your clips automatically.",_=>"Check your folders and finish setup."};
        StepNumber.Text=$"Step {step+1} of 3 · "+(step==0?"Folders":step==1?"Sorting rules":"Review");
        BackButton.Visibility=step==0?Visibility.Collapsed:Visibility.Visible;
        NextButton.Content=step==2?"Save & preview":"Continue  →";
        if(step==2)ReviewRules.ItemsSource=Draft.BuildRules();
    }
    void Browse(object sender,RoutedEventArgs e){
        bool source=((Button)sender).Tag.ToString()=="source";
        var picker=new Microsoft.Win32.OpenFolderDialog{Title=source?"Choose the folder your recorder saves into":"Choose a separate folder for your organized library"};
        var current=source?Draft.Source:Draft.Library;if(Directory.Exists(current))picker.InitialDirectory=current;
        if(picker.ShowDialog(Window.GetWindow(this))==true){if(source)Draft.Source=picker.FolderName;else Draft.Library=picker.FolderName;}
    }
    void PickPreset(object sender,RoutedEventArgs e)=>Pick(((Button)sender).Tag.ToString()!);
    public void Pick(string preset){
        Draft.Preset=preset;
        foreach(var (button,name) in new[]{(SimplePreset,"simple"),(ClipsPreset,"clips"),(ObsPreset,"obs")})button.Background=new SolidColorBrush((Color)ColorConverter.ConvertFromString(name==preset?"#403753":"#292D36"));
        ClipKeywordsPanel.Visibility=preset=="simple"?Visibility.Collapsed:Visibility.Visible;
        VerticalKeywordsPanel.Visibility=preset=="obs"?Visibility.Visible:Visibility.Collapsed;
    }
    void Next(object sender,RoutedEventArgs e){
        string? error=Draft.FolderError()??(step>0?Draft.RulesError():null);
        if(error!=null){ErrorText.Text=error;return;}
        if(step<2)ShowStep(step+1);else Completed?.Invoke(Draft);
    }
    void Back(object sender,RoutedEventArgs e)=>ShowStep(Math.Max(0,step-1));
    void CancelSetup(object sender,RoutedEventArgs e)=>Cancelled?.Invoke();
}
