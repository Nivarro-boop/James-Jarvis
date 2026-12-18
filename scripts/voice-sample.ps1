$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$root = Join-Path $env:RUNNER_TEMP 'JamesTest'
node read-assets.mjs (Join-Path $root 'James.exe')
if($LASTEXITCODE){throw 'Assets fehlen.'}
Copy-Item 'speech.wav' 'test-assets'
Invoke-WebRequest 'https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.2903.40/microsoft.web.webview2.1.0.2903.40.nupkg' -OutFile WV.zip
if ((Get-FileHash WV.zip -Algorithm SHA256).Hash -ne 'ef128016dd1e51c59178c827ed5b8aa3322c57afa8675d930f8109505542ad74') { throw 'Falsches SDK' }
Expand-Archive WV.zip -DestinationPath wv
Copy-Item wv/lib/net462/Microsoft.Web.WebView2.Core.dll .
Copy-Item wv/lib/net462/Microsoft.Web.WebView2.WinForms.dll .
Copy-Item wv/runtimes/win-x64/native/WebView2Loader.dll .
$refs=@("System.Windows.Forms","System.Drawing",(Resolve-Path Microsoft.Web.WebView2.Core.dll).Path,(Resolve-Path Microsoft.Web.WebView2.WinForms.dll).Path)
Add-Type -Language CSharp -ReferencedAssemblies $refs -OutputAssembly VoiceSample.exe -OutputType ConsoleApplication -TypeDefinition @'
using System;
using System.Windows.Forms;
using System.IO;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;
class VoiceSample {
 [STAThread] public static int Main(){
    int outcome=1;
    var gui=new Form();
    var timer=new Timer { Interval=120000 };
    timer.Tick+=(sender,args)=>{Console.WriteLine("Timeout");gui.Close();};
    timer.Start();
    var view=new WebView2{Dock=DockStyle.Fill};
    gui.Controls.Add(view);
    gui.Shown+=async (sender,args)=>{
      try {
        await view.EnsureCoreWebView2Async();
        var env = view.CoreWebView2;
        env.SetVirtualHostNameToFolderMapping("james.test",Path.GetFullPath("test-assets"),CoreWebView2HostResourceAccessKind.DenyCors);
        env.WebMessageReceived+=(src,msg)=>{
          var result=msg.TryGetWebMessageAsString();
          Console.WriteLine("WebView2 Mini: "+result);
          if(result.StartsWith("RESULT ")&&(result.ToLower().Contains("james")||result.ToLower().Contains("scroll")))outcome=0;
          gui.Close();
        };
        env.Navigate("https://james.test/index.html");
      } catch(Exception e) {Console.WriteLine(e.Message);gui.Close();}
    };
    Application.Run(gui);
    return outcome;
 }
}
'@
.\VoiceSample.exe
if($LASTEXITCODE){throw 'Lokale Spracherkennung in WebView2 fehlgeschlagen.'}
