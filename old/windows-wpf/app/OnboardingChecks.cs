using System.IO;
using System.Text.Json.Nodes;

namespace OBSFileSorter;
internal static class OnboardingChecks {
    internal static void Run(){
        string root=Path.Combine(Path.GetTempPath(),"obs-setup-check-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try{
            string source=Path.Combine(root,"Incoming"),library=Path.Combine(root,"Library");Directory.CreateDirectory(source);
            var draft=new SetupPlan();
            Require(draft.FolderError()!=null,"An empty source must not finish setup");
            draft.Source=source;draft.Library=source;
            Require(draft.FolderError()!=null,"The same folder cannot be source and destination");
            draft.Library=Path.Combine(source,"Nested");
            Require(draft.FolderError()!=null,"A nested destination must be rejected");
            draft.Library=root;
            Require(draft.FolderError()!=null,"An ancestor destination must be rejected");
            draft.Library=Path.GetPathRoot(root)!;
            Require(draft.FolderError()!=null,"A drive root must be rejected as an ancestor");
            draft.Library=library;
            Require(draft.FolderError()==null,"A new sibling library must be accepted");
            Require(!Directory.Exists(library),"Draft setup must not create folders");
            Require(draft.CopyFiles,"Copy must be the first-run default");
            var rules=draft.BuildRules();
            Require(rules.Count==1&&SetupPlan.Matches(rules[0],"Any recording.MKV"),"Simple setup must catch arbitrary recording names");
            draft.Preset="obs";rules=draft.BuildRules();
            Require(rules.First(r=>SetupPlan.Matches(r,"BACKTRACK replay.MP4")).Name=="Vertical clips","Vertical matches must take precedence over replay matches");
            Require(rules.First(r=>SetupPlan.Matches(r,"REPLAY round.mp4")).Name=="Highlights","Replay matching must ignore capital letters");
            Require(rules.Last().Keywords=="","The fallback must remain last");
            draft.ClipKeywords=" , ";Require(draft.RulesError()!=null,"Empty alternatives must not produce a broken preset");
            draft.ClipKeywords="moment, replay";
            Require(draft.RulesError()==null,"Custom keyword alternatives must be accepted");
            var original=JsonNode.Parse("""{"source_folder":"","user_key":"preserve me","auto_delete":true,"auto_delete_folders":true,"delete_length_minutes":7,"delete_length_days":14}""")!.AsObject();
            var model=new SettingsModel(original);
            Require(model.SourceFolder==""&&model.NeedsSetup,"An unconfigured user needs onboarding");
            Require(original["source_folder"]!.ToString()=="","Creating a draft must not alter existing settings");
            model.ApplySetup(draft);
            var saved=model.Validated(true);
            Require(!model.NeedsSetup&&model.KeepNames&&model.CopyFiles&&model.DateFolders,"Finished setup must enable the expected organization defaults");
            Require(!model.AutoDelete&&!model.DeleteFolders,"Setup must leave cleanup disabled");
            Require(saved["user_key"]!.ToString()=="preserve me","Unrelated legacy settings must survive setup");
            Require(!Directory.Exists(library),"Applying setup must not write recording folders");
            model.TestFilename="a MOMENT.mp4";
            Require(model.RuleTestResult.StartsWith("Highlights"),"The live tester must use custom keywords");
            model.Rules.First(r=>r.Name=="Highlights").Enabled=false;
            Require(model.RuleTestResult.StartsWith("Recordings"),"The live tester must respect disabled rules");
            model.Rules.Clear();Require(model.RuleTestResult.Contains("stay"),"Unmatched files must be explained");
            Require(WorkflowAction.Label(true,false,[])=="Set up library","Unconfigured users must see the setup action");
            Require(WorkflowAction.Label(false,false,[])=="Review files","Sorting must begin with an explicit review");
            Require(WorkflowAction.Label(false,true,[])=="Nothing to sort","An empty review must not offer a file operation");
            Require(WorkflowAction.Label(false,true,[new("clip.mp4","Clips","","Copy",""),new("busy.mp4","","","Skip","")])=="Copy 1 file","The primary action must explain copy mode and exclude skipped files");

        }finally{Directory.Delete(root,true);}
    }
    static void Require(bool condition,string message){if(!condition)throw new InvalidOperationException(message);}
}
