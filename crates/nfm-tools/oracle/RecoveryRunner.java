// Original Mad.drive: recovery input can balance passive wheel-compression rotation.
// No replacement dynamics or injected pose corrections.
class RecoveryRunner {
 public static void main(String[] args) {
  if(args.length>0&&args[0].equals("release")) { release();return; }
  System.out.println("magnitude,direction,tick,body_y,roll,visual_roll,left_comp,right_comp,left_latched,right_latched");
  for(int magnitude:new int[]{0,10})for(int direction:new int[]{4,8}) {
   Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
   ContO body=CandidateRepairRunner.initialize(mad,"skin");
   body.y=-8000;body.xy=mad.pxy=45;mad.loop=-1;
   mad.mtouch=mad.wtouch=false;
   mad.scy=new float[]{-magnitude,magnitude,-magnitude,magnitude};
   Control c=new Control();c.left=direction==4;c.right=direction==8;
   for(int tick=0;tick<42;tick++) {
    mad.drive(c,body,CandidateRepairRunner.trackers("skin"),new CheckPoints());
    System.out.println(magnitude+","+direction+","+tick+","+body.y+","+mad.pxy+","+body.xy+","+mad.lcomp+","+mad.rcomp+","+(mad.pl?1:0)+","+(mad.pr?1:0));
   }
  }
 }
 // Stay well above the height gate for both phases; never reposition after setup.
 static void release() {
  System.out.println("magnitude,direction,tick,body_y,roll,visual_roll,left_comp,right_comp,left_latched,right_latched,input");
  for(int direction:new int[]{4,8}) {
   Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
   ContO body=CandidateRepairRunner.initialize(mad,"skin");
   body.y=-30000;body.xy=mad.pxy=45;mad.loop=-1;
   mad.mtouch=mad.wtouch=false;
   mad.scy=new float[]{-10,10,-10,10};
   int balancedRoll=0;boolean reversed=false;
   for(int tick=0;tick<60;tick++) {
    boolean held=tick<42;
    Control c=new Control();c.left=held&&direction==4;c.right=held&&direction==8;
    int previousRoll=mad.pxy,previousVisual=body.xy;
    mad.drive(c,body,CandidateRepairRunner.trackers("skin"),new CheckPoints());
    if(body.y>=100||mad.loop!=-1||mad.mtouch||mad.wtouch||mad.pl||mad.pr)
     throw new AssertionError("recovery gate/contact/latch changed");
    if(tick==34)balancedRoll=mad.pxy;
    if(tick>34&&held&&(mad.pxy!=balancedRoll||body.xy!=balancedRoll))
     throw new AssertionError("held recovery did not reach a stationary balance");
    if(tick==41&&Math.max(mad.lcomp,mad.rcomp)<20)
     throw new AssertionError("held direction was not at full strength");
    // Require reversal while the original commanded channel is still positive:
    // it must not depend on Java's later release-counter undershoot.
    if(!held&&Math.max(mad.lcomp,mad.rcomp)>0&&(mad.pxy-previousRoll)*(direction==4?1:-1)>0&&(body.xy-previousVisual)*(direction==4?1:-1)>0)reversed=true;
    System.out.println("10,"+direction+","+tick+","+body.y+","+mad.pxy+","+body.xy+","+mad.lcomp+","+mad.rcomp+","+(mad.pl?1:0)+","+(mad.pr?1:0)+","+(held?direction:0));
   }
   if(!reversed)throw new AssertionError("releasing recovery did not reverse rotation");
   // Original Java may step past zero to -1; preserve and record that behavior.
   if(mad.lcomp>0||mad.rcomp>0)throw new AssertionError("released controls still command the original direction");
  }
 }

}
