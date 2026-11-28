using System.IO;

namespace OBSFileSorter;

/// <summary>A draft setup. It creates no folders and changes no saved settings.</summary>
public sealed class SetupPlan : Observable {
    string source="",library="",preset="simple",clipKeywords="replay, highlight, clip",verticalKeywords="backtrack, vertical";
    bool copy=true;
    public string Source {get=>source;set{source=value;Changed();}}
    public string Library {get=>library;set{library=value;Changed();}}
    public string Preset {get=>preset;set{preset=value;Changed();}}
    public string ClipKeywords {get=>clipKeywords;set{clipKeywords=value;Changed();}}
    public string VerticalKeywords {get=>verticalKeywords;set{verticalKeywords=value;Changed();}}
    public bool CopyFiles {get=>copy;set{copy=value;Changed();}}
    public string OutputSummary=>CopyFiles?"Copy files · keep your originals":"Move files · empty the source as files are sorted";
    public string LayoutSummary=>Preset switch{"obs"=>"Vertical clips + Highlights + Recordings","clips"=>"Highlights + Recordings",_=>"All videos → Recordings"};
    void Changed(){Notify(nameof(Source));Notify(nameof(Library));Notify(nameof(Preset));Notify(nameof(ClipKeywords));Notify(nameof(VerticalKeywords));Notify(nameof(CopyFiles));Notify(nameof(OutputSummary));Notify(nameof(LayoutSummary));Notify(nameof(Examples));}
    public static bool Overlaps(string a,string b){
        a=Path.TrimEndingDirectorySeparator(Path.GetFullPath(a));b=Path.TrimEndingDirectorySeparator(Path.GetFullPath(b));
        return a.Equals(b,StringComparison.OrdinalIgnoreCase)||a.StartsWith(Path.EndsInDirectorySeparator(b)?b:b+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)||b.StartsWith(Path.EndsInDirectorySeparator(a)?a:a+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase);
    }
    public string? FolderError(){
        try{
            if(string.IsNullOrWhiteSpace(Source)||!Path.IsPathFullyQualified(Source)||!Directory.Exists(Source))return "Choose the existing folder where your recorder saves videos.";
            if(string.IsNullOrWhiteSpace(Library)||!Path.IsPathFullyQualified(Library))return "Choose a separate folder for your organized library.";
            if(File.Exists(Library))return "The library must be a folder, not a file.";
            if(Overlaps(Source,Library))return "Choose separate folders. The source and library cannot be inside each other.";
            return null;
        }catch(Exception e)when(e is ArgumentException or IOException or NotSupportedException){return "One of these folder paths is not valid. Use Browse to choose it.";}
    }
    public string? RulesError(){
        if(Preset!="simple"&&!ClipKeywords.Split(',').Any(k=>!string.IsNullOrWhiteSpace(k)))return "Enter at least one keyword for highlights, such as replay.";
        if(Preset=="obs"&&!VerticalKeywords.Split(',').Any(k=>!string.IsNullOrWhiteSpace(k)))return "Enter at least one keyword for vertical clips, such as backtrack.";
        return null;
    }
    public List<RuleModel> BuildRules(){
        var rules=new List<RuleModel>();
        if(Preset=="obs")rules.Add(new(){Name="Vertical clips",Keywords=VerticalKeywords.Trim(),Destination=Path.Combine(Library.Trim(),"Vertical clips")});
        if(Preset!="simple")rules.Add(new(){Name="Highlights",Keywords=ClipKeywords.Trim(),Destination=Path.Combine(Library.Trim(),"Highlights")});
        rules.Add(new(){Name="Recordings",Keywords="",Destination=Path.Combine(Library.Trim(),"Recordings")});
        return rules;
    }
    public List<SetupExample> Examples=>new[]{"Recording 2026-10-27.mkv","Replay final round.mp4","Backtrack overtime.mp4"}.Select(name=>{
        var rule=BuildRules().First(r=>Matches(r,name));
        return new SetupExample(name,rule.Name,rule.Destination);
    }).ToList();
    public static bool Matches(RuleModel rule,string filename)=>rule.Enabled&&(string.IsNullOrWhiteSpace(rule.Keywords)||rule.Keywords.Split(',').Where(k=>!string.IsNullOrWhiteSpace(k)).Any(k=>filename.Contains(k.Trim(),StringComparison.OrdinalIgnoreCase)));
}
public sealed record SetupExample(string Filename,string Category,string Destination);
