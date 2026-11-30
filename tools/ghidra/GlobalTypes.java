// args: <function list file (hex entry per line, # comments)> <out.tsv>: for each listed function, the decompiler's type of
// every global it uses (HighFunction global symbol map): function, name, address, data type, signed (option C: run on
// the player's machine by decompile_game.py step 7).
import ghidra.app.script.GhidraScript; import ghidra.app.decompiler.*; import ghidra.program.model.listing.*;
import ghidra.program.model.pcode.*; import ghidra.program.model.data.*; import java.io.*; import java.nio.file.*;
public class GlobalTypes extends GhidraScript { public void run() throws Exception {
  String[] a=getScriptArgs(); DecompInterface d=new DecompInterface(); d.openProgram(currentProgram);
  try(PrintWriter w=new PrintWriter(new FileWriter(a[1]))){ w.println("func\tname\taddr\ttype\tsigned");
    for(String l:Files.readAllLines(Paths.get(a[0]))){ l=l.trim(); if(l.isEmpty()||l.startsWith("#")) continue;
      Function f=getFunctionAt(toAddr(Long.parseLong(l,16))); if(f==null){ println("no function "+l); continue; }
      DecompileResults r=d.decompileFunction(f,120,monitor); HighFunction hf=r.getHighFunction(); if(hf==null) continue;
      for(var it=hf.getGlobalSymbolMap().getSymbols(); it.hasNext();){ HighSymbol s=it.next(); DataType t=s.getDataType();
        String sg = (t instanceof AbstractIntegerDataType ai) ? (ai.isSigned()?"1":"0") : "-";
        String ad = s.getStorage()!=null && s.getStorage().getMinAddress()!=null ? s.getStorage().getMinAddress().toString() : "-";
        w.println(l+"\t"+s.getName()+"\t"+ad+"\t"+t.getName()+"\t"+sg); } } }
  println("GlobalTypes done");
}}
