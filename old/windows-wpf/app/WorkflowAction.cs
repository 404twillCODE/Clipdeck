namespace OBSFileSorter;
internal static class WorkflowAction {
    internal static string Label(bool needsSetup,bool reviewed,IEnumerable<PlanRow> rows){
        if(needsSetup)return "Set up library";
        if(!reviewed)return "Review files";
        var actions=rows.Where(r=>r.Action!="Skip").ToArray();
        if(actions.Length==0)return "Nothing to sort";
        string verb=actions.All(r=>r.Action=="Copy")?"Copy":actions.All(r=>r.Action=="Move")?"Move":"Sort";
        return $"{verb} {actions.Length} "+(actions.Length==1?"file":"files");
    }
}
