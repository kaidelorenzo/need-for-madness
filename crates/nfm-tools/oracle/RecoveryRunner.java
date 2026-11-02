// Original Mad.drive: recovery input can balance passive wheel-compression rotation.
// No replacement dynamics or injected pose corrections.
class RecoveryRunner {
 public static void main(String[] args) {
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
}
