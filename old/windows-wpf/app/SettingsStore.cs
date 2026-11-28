using System.IO;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace OBSFileSorter;

public static class SettingsStore {
    static JsonObject Defaults()=>new(){
        ["source_folder"]="",["backtrack_folder"]="",["replay_folder"]="",
        ["recording_folder"]="",["vault_destination_folder"]="",
        ["auto_delete"]=false,["delete_length_minutes"]=7,
        ["auto_delete_folders"]=false,["delete_length_days"]=14
    };

    static JsonObject Read(string path){
        var value=JsonNode.Parse(File.ReadAllText(path)) as JsonObject
            ?? throw new JsonException("Settings must be a JSON object.");
        var defaults=Defaults();
        foreach(var pair in defaults){
            if(value[pair.Key] is null)value[pair.Key]=pair.Value?.DeepClone();
            if(pair.Key.EndsWith("_folder"))_ = value[pair.Key]!.GetValue<string>();
            else if(pair.Key.StartsWith("auto_delete"))_ = value[pair.Key]!.GetValue<bool>();
            else if(!int.TryParse(value[pair.Key]!.ToString(),out int number)||number<=0)
                throw new JsonException("Cleanup thresholds must be positive whole numbers.");
        }
        return value;
    }

    static JsonObject? TryRead(string path){
        try{return Read(path);}
        catch(Exception e) when(e is IOException or JsonException or InvalidOperationException or FormatException){return null;}
    }

    public static void Remember(string folder,JsonObject settings){
        Directory.CreateDirectory(folder);
        Write(Path.Combine(folder,"settings.last-good.json"),settings);
    }

    static void Write(string path,JsonObject settings){
        string temporary=path+"."+Guid.NewGuid().ToString("N")+".tmp";
        try{
            File.WriteAllText(temporary,settings.ToJsonString(new JsonSerializerOptions{WriteIndented=true}));
            File.Move(temporary,path,true);
        }finally{if(File.Exists(temporary))File.Delete(temporary);}
    }

    public static JsonObject Load(string folder){
        Directory.CreateDirectory(folder);
        string path=Path.Combine(folder,"settings.json");
        var settings=TryRead(path);
        if(settings is null){
            string backups=Path.Combine(folder,"Backups");
            Directory.CreateDirectory(backups);
            if(File.Exists(path))File.Copy(path,Path.Combine(backups,"settings-unreadable-"+DateTime.UtcNow.ToString("yyyyMMdd-HHmmss")+"-"+Guid.NewGuid().ToString("N")+".json"));
            settings=TryRead(Path.Combine(folder,"settings.last-good.json"));
            if(settings is null){
                settings=TryRead(Path.Combine(backups,"original-settings.json"))??Defaults();
                // An old backup must not unexpectedly re-enable file deletion.
                settings["auto_delete"]=false;settings["auto_delete_folders"]=false;
            }
            Write(path,settings);
        }
        // Persist any merged missing keys so the Python engine reads the same
        // complete configuration as the desktop interface.
        if(!JsonNode.DeepEquals(JsonNode.Parse(File.ReadAllText(path)),settings))Write(path,settings);
        Remember(folder,settings);
        return settings;
    }
}
