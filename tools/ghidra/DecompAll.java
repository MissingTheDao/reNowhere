import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.listing.*;
import java.io.*;
// args: outdir : decompile every function to outdir/<entry>.c (resumable: existing files are skipped).
// Per function: RENOWHERE_DECOMPILE_SECONDS (120) timeout ("INCOMPLETE <entry>" in the log: decompile_game.py then reports it), 64 MB payload cap, exceptions logged to failed.tsv and skipped. current.txt = function in progress.
// Functions over MAXBODY bytes are skipped (logged as "skipped size"); the decompiler process is recycled every 2000 functions.
public class DecompAll extends GhidraScript {
  // a line at most every 20 s, so the build's watchdog on a quiet log sees a slow PC working (review 2026-12-23)
  long beat = 0;
  void at(String f) { long n = System.currentTimeMillis(); if (n - beat > 20000) { beat = n; println("at " + f); } }
  public void run() throws Exception {
    File od=new File(getScriptArgs()[0]); od.mkdirs();
    DecompileOptions o=new DecompileOptions(); o.setMaxPayloadMBytes(64);
    DecompInterface d=new DecompInterface(); d.setOptions(o); d.openProgram(currentProgram);
    int n=0, done=0, fail=0; final int limit=Integer.parseInt(System.getenv().getOrDefault("RENOWHERE_DECOMPILE_SECONDS", "120"));
    try(PrintWriter ix=new PrintWriter(new FileWriter(new File(od,"index.tsv"),true));
        PrintWriter fl=new PrintWriter(new FileWriter(new File(od,"failed.tsv"),true))){
      for(Function f:currentProgram.getFunctionManager().getFunctions(true)){
        n++; File out=new File(od,f.getEntryPoint()+".c"); if(out.exists()) continue;
        long sz=f.getBody().getNumAddresses();
        if(sz>100000){ fail++; fl.println(f.getEntryPoint()+"\tskipped size "+sz); fl.flush();
          try(PrintWriter w=new PrintWriter(new FileWriter(out))){ w.println("// skipped: function body "+sz+" bytes (over the export limit)"); } continue; }
        try(PrintWriter cur=new PrintWriter(new FileWriter(new File(od,"current.txt")))){ cur.println(f.getEntryPoint()+" "+f.getBody().getNumAddresses()); }
        try{
          at(f.getEntryPoint().toString()); DecompileResults r=d.decompileFunction(f,limit,monitor);
          try(PrintWriter w=new PrintWriter(new FileWriter(out))){
            w.println(r.decompileCompleted()?r.getDecompiledFunction().getC():"// failed: "+r.getErrorMessage());
          }
          if(!r.decompileCompleted()){ fail++; fl.println(f.getEntryPoint()+"\t"+r.getErrorMessage()); fl.flush(); println("INCOMPLETE "+f.getEntryPoint()+(r.isTimedOut()?" time limit":" error")); }
          ix.println(f.getEntryPoint()+"\t"+f.getBody().getNumAddresses()+"\t"+f.getName());
        }catch(Throwable t){
          fail++; fl.println(f.getEntryPoint()+"\t"+t); fl.flush(); println("INCOMPLETE "+f.getEntryPoint()+" exception");
          d.dispose(); d=new DecompInterface(); d.setOptions(o); d.openProgram(currentProgram);
        }
        if(++done%2000==0){ ix.flush(); d.dispose(); d=new DecompInterface(); d.setOptions(o); d.openProgram(currentProgram); println("decompiled "+done+" (total seen "+n+", failed "+fail+")"); }
      }
    }
    println("DONE functions="+n+" decompiled="+done+" failed="+fail);
  }
}
