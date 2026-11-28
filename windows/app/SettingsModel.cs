using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Runtime.CompilerServices;
using System.Text.Json.Nodes;
namespace OBSFileSorter;
public class Observable:INotifyPropertyChanged {
    public event PropertyChangedEventHandler? PropertyChanged;
    public void Notify([CallerMemberName]string? name=null)=>PropertyChanged?.Invoke(this,new(name));
}
public sealed class RuleModel:Observable {
    string name="New category",keywords="",destination="";bool enabled=true;
    public string Name{get=>name;set{name=value;Notify();}}
    public string Keywords{get=>keywords;set{keywords=value;Notify();}}
    public string Destination{get=>destination;set{destination=value;Notify();}}
    public bool Enabled{get=>enabled;set{enabled=value;Notify();}}
    public JsonObject Json()=>new(){["name"]=Name,["keywords"]=Keywords,["destination"]=Destination,["enabled"]=Enabled};
}
public sealed record ActivityRow(string Time,string Message);
public sealed record PlanRow(string Filename,string Category,string Destination,string Action,string Reason);
public sealed class SettingsModel:Observable {
    readonly JsonObject original;
    public event Action? Edited;
    string source,extensions,vault,categories,minutes,days,pending="—",testFilename="Replay example.mp4";
    bool dateFolders,keepNames,copyFiles,autoDelete,deleteFolders;
    public ObservableCollection<RuleModel> Rules{get;}=[];
    public ObservableCollection<ActivityRow> Activity{get;}=[];
    public ObservableCollection<PlanRow> Plan{get;}=[];
    string Get(string key,string fallback="")=>original[key]?.ToString()??fallback;
    bool GetBool(string key,bool fallback=false)=>original[key]?.GetValue<bool>()??fallback;
    public SettingsModel(JsonObject config){
        original=(JsonObject)config.DeepClone();source=Get("source_folder");extensions=Get("extensions","mp4");vault=Get("vault_destination_folder");
        categories=Get("vault_categories",string.IsNullOrEmpty(source)?"Favorites":"Fortnite, R.E.P.O, Random");
        minutes=Get("delete_length_minutes","7");days=Get("delete_length_days","14");dateFolders=GetBool("date_folders",true);keepNames=GetBool("keep_names");copyFiles=GetBool("copy_files");autoDelete=GetBool("auto_delete");deleteFolders=GetBool("auto_delete_folders");
        if(config["rules"] is JsonArray rules){foreach(var r in rules)Add(new(){Name=r?["name"]?.ToString()??"Category",Keywords=r?["keywords"]?.ToString()??"",Destination=r?["destination"]?.ToString()??"",Enabled=r?["enabled"]?.GetValue<bool>()??true});}
        else foreach(var (name,word,key) in new[]{("Vertical clips","backtrack","backtrack_folder"),("Horizontal clips","replay","replay_folder"),("Recordings","","recording_folder")})Add(new(){Name=name,Keywords=word,Destination=Get(key),Enabled=!string.IsNullOrEmpty(Get(key))||string.IsNullOrEmpty(source)});
        Rules.CollectionChanged+=(_,_)=>Changed();
    }
    void Changed([CallerMemberName]string? name=null){Notify(name);Notify(nameof(RuleSummary));Notify(nameof(CleanupSummary));Notify(nameof(RuleTestResult));Edited?.Invoke();}
    public bool NeedsSetup=>string.IsNullOrWhiteSpace(SourceFolder)||!Rules.Any(r=>r.Enabled&&!string.IsNullOrWhiteSpace(r.Destination));
    public string TestFilename{get=>testFilename;set{testFilename=value;Notify();Notify(nameof(RuleTestResult));}}
    public string RuleTestResult{get{
        if(string.IsNullOrWhiteSpace(TestFilename))return "Type a filename to check which rule it matches. No files are changed.";
        var rule=Rules.FirstOrDefault(r=>SetupPlan.Matches(r,TestFilename));
        return rule==null?"No rule matches. This file will stay in the recording folder.":$"{rule.Name} → "+(string.IsNullOrWhiteSpace(rule.Destination)?"Choose a destination for this rule.":rule.Destination);
    }}
    public void ApplySetup(SetupPlan plan){
        SourceFolder=plan.Source.Trim();Extensions="mp4, mkv, mov, webm, m4v, avi, ts";
        Rules.Clear();foreach(var rule in plan.BuildRules())Add(rule);
        CopyFiles=plan.CopyFiles;KeepNames=true;DateFolders=true;AutoDelete=false;DeleteFolders=false;
        VaultFolder="";Categories="Favorites";
    }
    public void Add(RuleModel rule,int index=-1){rule.PropertyChanged+=(_,_)=>Changed();if(index<0)Rules.Add(rule);else Rules.Insert(index,rule);}
    public string SourceFolder{get=>source;set{source=value;Changed();}}
    public string Extensions{get=>extensions;set{extensions=value;Changed();}}
    public string VaultFolder{get=>vault;set{vault=value;Changed();}}
    public string Categories{get=>categories;set{categories=value;Changed();}}
    public string Minutes{get=>minutes;set{minutes=value;Changed();}}
    public string Days{get=>days;set{days=value;Changed();}}
    public bool DateFolders{get=>dateFolders;set{dateFolders=value;Changed();}}
    public bool KeepNames{get=>keepNames;set{keepNames=value;Changed();}}
    public bool CopyFiles{get=>copyFiles;set{copyFiles=value;Changed();}}
    public bool AutoDelete{get=>autoDelete;set{autoDelete=value;Changed();}}
    public bool DeleteFolders{get=>deleteFolders;set{deleteFolders=value;Changed();}}
    public string Pending{get=>pending;set{pending=value;Notify();}}
    public string RuleSummary=>$"{Rules.Count(r=>r.Enabled)} active rules";
    public string CleanupSummary=>!AutoDelete&&!DeleteFolders?"Cleanup is off":AutoDelete&&DeleteFolders?"Both cleanup options on":AutoDelete?"Short recordings on":"Old folders on";
    public JsonObject Validated(bool requireSource=false){
        if(!int.TryParse(Minutes,out int min)||min<=0||!int.TryParse(Days,out int days)||days<=0)throw new ArgumentException("Enter positive whole numbers for cleanup thresholds.");
        if(requireSource&&string.IsNullOrWhiteSpace(SourceFolder))throw new ArgumentException("Choose a source folder in Setup first.");
        var copy=(JsonObject)original.DeepClone();copy["source_folder"]=SourceFolder.Trim();copy["extensions"]=Extensions;copy["vault_destination_folder"]=VaultFolder.Trim();copy["vault_categories"]=Categories;
        copy["date_folders"]=DateFolders;copy["keep_names"]=KeepNames;copy["copy_files"]=CopyFiles;copy["auto_delete"]=AutoDelete;copy["auto_delete_folders"]=DeleteFolders;copy["delete_length_minutes"]=min;copy["delete_length_days"]=days;copy["rules"]=new JsonArray(Rules.Select(r=>(JsonNode)r.Json()).ToArray());return copy;
    }
}
