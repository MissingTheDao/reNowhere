// Create functions at .data pointers into .text and after padding runs in uncovered .text; then re-analyse.
import ghidra.app.script.GhidraScript; import ghidra.program.model.address.*; import ghidra.program.model.mem.*;
import ghidra.app.cmd.function.CreateFunctionCmd; import ghidra.app.cmd.disassemble.DisassembleCommand;
public class AddMissing extends GhidraScript { public void run() throws Exception {
  Memory m=currentProgram.getMemory(); MemoryBlock t=m.getBlock(".text"), d=m.getBlock(".data");
  var fm=currentProgram.getFunctionManager(); int made=0;
  for(int pass=0;pass<4;pass++){ int before=made;
    // 1. pointers in .data
    for(Address a=d.getStart(); a.compareTo(d.getEnd().subtract(3))<0; a=a.add(4)){
      long v=m.getInt(a)&0xffffffffL; if(v<t.getStart().getOffset()||v>t.getEnd().getOffset()) continue;
      Address x=toAddr(v); if(fm.getFunctionContaining(x)!=null) continue;
      new DisassembleCommand(x,null,true).applyTo(currentProgram,monitor);
      if(new CreateFunctionCmd(x).applyTo(currentProgram,monitor)) made++; }
    // 2. after 0x90/0xCC padding inside uncovered text, aligned to 16
    for(Address a=t.getStart(); a.compareTo(t.getEnd())<0; a=a.add(16)){
      if(fm.getFunctionContaining(a)!=null) continue; byte b=m.getByte(a);
      if(b==(byte)0x90||b==(byte)0xcc||b==0) continue;
      byte p=m.getByte(a.subtract(1)); if(p!=(byte)0x90&&p!=(byte)0xcc&&p!=(byte)0xc3) continue;
      new DisassembleCommand(a,null,true).applyTo(currentProgram,monitor);
      if(new CreateFunctionCmd(a).applyTo(currentProgram,monitor)) made++; }
    println("pass "+pass+" made "+(made-before)); if(made==before) break; }
  analyzeChanges(currentProgram); println("AddMissing total "+made);
}}
