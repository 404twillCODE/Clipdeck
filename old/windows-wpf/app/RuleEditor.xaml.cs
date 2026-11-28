using System.IO;
using System.Windows;
using System.Windows.Controls;

namespace OBSFileSorter;
public partial class RuleEditor : UserControl {
    public RuleModel Draft {get;private set;}=new();
    public RuleModel? Original {get;private set;}
    public event Action<RuleModel,RuleModel?>? Completed;
    public event Action? Cancelled;
    string source="";
    public RuleEditor(){InitializeComponent();}
    public void Start(string source,RuleModel? original=null){
        this.source=source;Original=original;
        Draft=new(){Name=original?.Name??"",Keywords=original?.Keywords??"replay, highlight",Destination=original?.Destination??"",Enabled=original?.Enabled??true};
        DataContext=Draft;Draft.PropertyChanged+=(_,_)=>{ErrorText.Text="";UpdateTest();};
        EditorTitle.Text=original==null?"Add a sorting rule":"Edit sorting rule";
        CatchAll.IsChecked=original!=null&&string.IsNullOrWhiteSpace(original.Keywords);
        KeywordsPanel.Visibility=CatchAll.IsChecked==true?Visibility.Collapsed:Visibility.Visible;
        ErrorText.Text="";UpdateTest();
    }
    void MatchModeChanged(object sender,RoutedEventArgs e){if(KeywordsPanel==null)return;KeywordsPanel.Visibility=CatchAll.IsChecked==true?Visibility.Collapsed:Visibility.Visible;UpdateTest();}
    void TestChanged(object sender,TextChangedEventArgs e)=>UpdateTest();
    void UpdateTest(){
        if(TestResult==null||SampleName==null)return;
        bool matches=CatchAll.IsChecked==true||(!string.IsNullOrWhiteSpace(Draft.Keywords)&&Draft.Keywords.Split(',').Where(k=>!string.IsNullOrWhiteSpace(k)).Any(k=>SampleName.Text.Contains(k.Trim(),StringComparison.OrdinalIgnoreCase)));
        TestResult.Text=string.IsNullOrWhiteSpace(SampleName.Text)?"Type an example filename. Nothing is changed.":matches?"Matches this rule → "+(string.IsNullOrWhiteSpace(Draft.Name)?"Your category":Draft.Name):"Doesn’t match this rule. Try a word from the filename.";
    }
    void Browse(object sender,RoutedEventArgs e){var dialog=new Microsoft.Win32.OpenFolderDialog{Title="Choose this category’s destination"};if(Directory.Exists(Draft.Destination))dialog.InitialDirectory=Draft.Destination;if(dialog.ShowDialog(Window.GetWindow(this))==true)Draft.Destination=dialog.FolderName;}
    void Apply(object sender,RoutedEventArgs e){
        try{
            if(string.IsNullOrWhiteSpace(Draft.Name)){ErrorText.Text="Give the category a name.";return;}
            if(string.IsNullOrWhiteSpace(Draft.Destination)||!Path.IsPathFullyQualified(Draft.Destination)||File.Exists(Draft.Destination)){ErrorText.Text="Choose a destination folder.";return;}
            if(!string.IsNullOrWhiteSpace(source)&&SetupPlan.Overlaps(source,Draft.Destination)){ErrorText.Text="Choose a destination separate from the recording folder.";return;}
            if(CatchAll.IsChecked!=true&&!Draft.Keywords.Split(',').Any(k=>!string.IsNullOrWhiteSpace(k))){ErrorText.Text="Enter a keyword, or turn on the catch-all option.";return;}
            if(CatchAll.IsChecked==true)Draft.Keywords="";
            Draft.Name=Draft.Name.Trim();Draft.Destination=Draft.Destination.Trim();
            Completed?.Invoke(Draft,Original);
        }catch(Exception ex)when(ex is ArgumentException or IOException or NotSupportedException){ErrorText.Text="That folder path is not valid. Use Browse to choose a folder.";}
    }
    void Cancel(object sender,RoutedEventArgs e)=>Cancelled?.Invoke();
    public void ShowError(string text)=>ErrorText.Text=text;
}
