// Offline benchmark helper. Receive synthetic 16 kHz PCM on a pipe only.
// A fresh recognizer for each condition avoids session history or adaptation.
using System;
using System.Globalization;
using System.IO;
using System.Speech.AudioFormat;
using System.Speech.Recognition;
using System.Text;
using System.Threading;

internal static class SyntheticDictation
{
    private static int Main(string[] args)
    {
        if (args.Length != 1 || (args[0] != "zh-TW" && args[0] != "en-US") ||
            !Console.IsInputRedirected || !Console.IsOutputRedirected) return 2;
        try
        {
            using (var input = new MemoryStream())
            using (var done = new ManualResetEvent(false))
            using (var engine = new SpeechRecognitionEngine(CultureInfo.GetCultureInfo(args[0])))
            {
                Console.OpenStandardInput().CopyTo(input);
                if (input.Length < 32000 || input.Length > 32000 * 60 || input.Length % 2 != 0) return 3;
                input.Position = 0;
                engine.UpdateRecognizerSetting("AdaptationOn", 0);
                if (Convert.ToInt32(engine.QueryRecognizerSetting("AdaptationOn")) != 0) return 4;
                engine.SetInputToAudioStream(input, new SpeechAudioFormatInfo(
                    16000, AudioBitsPerSample.Sixteen, AudioChannel.Mono));
                engine.LoadGrammar(new DictationGrammar());
                var words = new StringBuilder();
                bool failed = true;
                engine.SpeechRecognized += delegate(object sender, SpeechRecognizedEventArgs e) {
                    words.Append(e.Result.Text).Append(" ");
                };
                engine.RecognizeCompleted += delegate(object sender, RecognizeCompletedEventArgs e) {
                    failed = e.Error != null || e.Cancelled;
                    done.Set();
                };
                engine.RecognizeAsync(RecognizeMode.Multiple);
                if (!done.WaitOne(TimeSpan.FromSeconds(75))) return 5;
                if (failed) return 6;
                byte[] result = Encoding.UTF8.GetBytes(words.ToString());
                Console.OpenStandardOutput().Write(result, 0, result.Length);
                return 0;
            }
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine(ex.GetType().Name);
            return 7;
        }
    }
}
