// args: <function list file (hex entry per line, # comments)> <out.tsv>: for each listed function, the decompiler's type of
// every global it uses (HighFunction global symbol map): function, name, address, data type, signed (option C: run on
// the player's machine by decompile_game.py step 7).
import ghidra.app.script.GhidraScript; import ghidra.app.decompiler.*; import ghidra.program.model.listing.*;
import ghidra.program.model.pcode.*; import ghidra.program.model.data.*; import java.io.*; import java.nio.file.*;
public class GlobalTypes extends GhidraScript {
  // a line at most every 20 s, so the build's watchdog on a quiet log sees a slow PC working (review 2026-12-23)
  long beat = 0;
  void at(String f) { long n = System.currentTimeMillis(); if (n - beat > 20000) { beat = n; println("at " + f); } }
 public void run() throws Exception {
  String[] a=getScriptArgs(); DecompInterface d=new DecompInterface(); d.openProgram(currentProgram); final int limit=Integer.parseInt(System.getenv().getOrDefault("RENOWHERE_DECOMPILE_SECONDS", "120"));
  try(PrintWriter w=new PrintWriter(new FileWriter(a[1]))){ w.println("func\tname\taddr\ttype\tsigned");
    for(String l:Files.readAllLines(Paths.get(a[0]))){ l=l.trim(); if(l.isEmpty()||l.startsWith("#")) continue;
      Function f=getFunctionAt(toAddr(Long.parseLong(l,16))); if(f==null){ println("no function "+l); continue; }
      at(l); DecompileResults r=d.decompileFunction(f,limit,monitor);
      if(!r.decompileCompleted()) println("INCOMPLETE "+l+(r.isTimedOut()?" time limit":" error"));
      HighFunction hf=r.getHighFunction(); if(hf==null) continue;
      for(var it=hf.getGlobalSymbolMap().getSymbols(); it.hasNext();){ HighSymbol s=it.next(); DataType t=s.getDataType();
        String sg = (t instanceof AbstractIntegerDataType ai) ? (ai.isSigned()?"1":"0") : "-";
        String ad = s.getStorage()!=null && s.getStorage().getMinAddress()!=null ? s.getStorage().getMinAddress().toString() : "-";
        w.println(l+"\t"+s.getName()+"\t"+ad+"\t"+t.getName()+"\t"+sg); } } }
  println("GlobalTypes done");
}}
