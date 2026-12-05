using System.Diagnostics;
using System.Text;
using System.Windows.Forms;

namespace MimiLauncher;

static class Program
{
    static string Dir = AppContext.BaseDirectory.TrimEnd('\\');

    static (int code, string text) Run(string verb)
    {
        var cfg = Path.Combine(Dir, "config.yaml");
        var psi = new ProcessStartInfo("py", $"-m dispatcher --config \"{cfg}\" {verb}")
        {
            WorkingDirectory = Dir, UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardOutput = true, RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8,
        };
        try
        {
            using var p = Process.Start(psi)!;
            var o = p.StandardOutput.ReadToEndAsync(); var e = p.StandardError.ReadToEndAsync();
            if (!p.WaitForExit(60000)) return (1, "Timed out.");
            return (p.ExitCode, (o.Result + e.Result).Trim());
        }
        catch (Exception ex) { return (1, "Could not run Python (`py`): " + ex.Message); }
    }

    [STAThread]
    static void Main(string[] args)
    {
        if (!File.Exists(Path.Combine(Dir, "config.yaml")))
        {
            MessageBox.Show("config.yaml is missing in " + Dir + ".\nCopy config.example.yaml to config.yaml and fill it in (see README, section 2).",
                "Mimi", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }
        var stopOnly = args.Contains("--stop");
        if (!stopOnly)
        {
            var (code, text) = Run("start");
            var already = text.Contains("dispatcher: already running") && text.Contains("companion: already running");
            if (!already)
            {
                MessageBox.Show(text, "Mimi", MessageBoxButtons.OK, code == 0 ? MessageBoxIcon.Information : MessageBoxIcon.Warning);
                return;
            }
            if (MessageBox.Show("Mimi and the dispatcher are already running.\n\nStop them?", "Mimi",
                    MessageBoxButtons.YesNo, MessageBoxIcon.Question) != DialogResult.Yes) return;
        }
        var (_, stopText) = Run("stop");
        MessageBox.Show(stopText, "Mimi", MessageBoxButtons.OK, MessageBoxIcon.Information);
    }
}
