param([string]$path,[int]$holdMs=0,[string]$look='')
# path: "x,y,ms;x,y,ms": glide to each point in that many ms. The button goes down at the first and up at the last.
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System; using System.Drawing; using System.Diagnostics; using System.Runtime.InteropServices; using System.Threading;
public static class M {
 [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
 [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] static extern void mouse_event(uint f,int x,int y,uint d,UIntPtr e);
 public static void Go(string s,int hold,string look){ SetProcessDPIAware(); var P=s.Split(';'); double px=0,py=0; bool first=true;
  foreach(var q in P){ var a=q.Split(','); double x=double.Parse(a[0]),y=double.Parse(a[1]),ms=double.Parse(a[2]);
   if(first){SetCursorPos((int)x,(int)y);Thread.Sleep(300);mouse_event(2,0,0,0,UIntPtr.Zero);Thread.Sleep(80);first=false;}
   else{var w=Stopwatch.StartNew();while(true){double k=Math.Min(1,w.Elapsed.TotalMilliseconds/ms);SetCursorPos((int)(px+(x-px)*k),(int)(py+(y-py)*k));if(k>=1)break;Thread.Sleep(2);}}
   px=x;py=y;}
  if(hold>0)Thread.Sleep(hold);
  if(look!=""){int n=0;using(var b=new Bitmap(128,128)){using(var g=Graphics.FromImage(b))g.CopyFromScreen((int)px-64,(int)py-64,0,0,b.Size);b.Save(look);for(int i=0;i<128;i++)for(int j=0;j<128;j++){var c=b.GetPixel(i,j);if(c.R==238&&c.G==107&&c.B==77)n++;}}Console.WriteLine("SHELL "+n);} mouse_event(4,0,0,0,UIntPtr.Zero);}
}
"@
[M]::Go($path,$holdMs,$look)
