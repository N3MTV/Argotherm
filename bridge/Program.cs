// Pont minimal vers LibreHardwareMonitor : aucune logique, uniquement le relevé brut.
// Entrée  : une ligne "cpu,gpu,board,controller,storage,memory" [TAB nom de disque à ne pas lire]...
// Sortie  : une ligne JSON avec tout le matériel et les dernières valeurs connues.
using System.Text;
using System.Text.Json;
using LibreHardwareMonitor.Hardware;

var computer = new Computer
{
    IsCpuEnabled = true, IsGpuEnabled = true, IsMotherboardEnabled = true,
    IsControllerEnabled = true, IsMemoryEnabled = true, IsStorageEnabled = true,
};
Console.OutputEncoding = new UTF8Encoding(false);
Console.InputEncoding = new UTF8Encoding(false);
computer.Open();

IEnumerable<IHardware> All(IEnumerable<IHardware> list) =>
    list.SelectMany(h => new[] { h }.Concat(All(h.SubHardware)));

string Family(IHardware h) => h.HardwareType switch
{
    HardwareType.Cpu => "cpu",
    HardwareType.GpuNvidia or HardwareType.GpuAmd or HardwareType.GpuIntel => "gpu",
    HardwareType.Storage => "storage",
    HardwareType.Memory => "memory",
    // Carte mère et puces soudées ; le reste (hubs, AIO USB...) n'est lu que pour le refroidissement.
    HardwareType.Motherboard or HardwareType.SuperIO or HardwareType.EmbeddedController => "board",
    _ => "controller",
};

string? line;
while ((line = Console.ReadLine()) is not null)
{
    var parts = line.Split('\t');
    var wanted = parts[0].Split(',').ToHashSet();
    var skipped = parts.Skip(1).ToHashSet(StringComparer.OrdinalIgnoreCase);
    var all = All(computer.Hardware).ToList();
    foreach (var h in all)
    {
        if (!wanted.Contains(Family(h))) continue;
        if (h.HardwareType == HardwareType.Storage &&
            skipped.Contains(string.Join(' ', h.Name.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries)))) continue;
        try { h.Update(); }
        catch (Exception ex) { Console.Error.WriteLine($"{h.Name} : {ex.Message}"); }
    }

    using var buffer = new MemoryStream();
    using (var json = new Utf8JsonWriter(buffer))
    {
        json.WriteStartArray();
        foreach (var h in all)
        {
            json.WriteStartObject();
            json.WriteString("type", h.HardwareType.ToString());
            json.WriteString("name", h.Name);
            json.WriteString("id", h.Identifier.ToString());
            json.WriteStartArray("sensors");
            foreach (var s in h.Sensors)
            {
                json.WriteStartObject();
                json.WriteString("type", s.SensorType.ToString());
                json.WriteString("name", s.Name);
                json.WriteString("id", s.Identifier.ToString());
                if (s.Value is float v && float.IsFinite(v)) json.WriteNumber("value", v);
                json.WriteEndObject();
            }
            json.WriteEndArray();
            json.WriteEndObject();
        }
        json.WriteEndArray();
    }
    Console.WriteLine(Encoding.UTF8.GetString(buffer.ToArray()));
    Console.Out.Flush();
}
computer.Close();
