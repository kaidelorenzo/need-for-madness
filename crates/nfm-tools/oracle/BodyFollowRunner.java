// The unmodified Java movement pass follows a fixed physical target in flight.
class BodyFollowRunner {
 public static void main(String[] args) {
  System.out.println("axis,physical,initial_visual,visual");
  for(int axis=0;axis<2;axis++)for(int target:new int[]{-180,0,180,720})for(int error:new int[]{-90,-31,-5,-4,-3,0,3,4,5,31,90}) {
   Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
   ContO body=new ContO();body.m=mad.m;body.y=-10000;mad.power=98;
   int visual=target+error;
   if(axis==0){mad.pxy=target;body.xy=visual;}else{mad.pzy=target;body.zy=visual;}
   mad.drive(new Control(),body,LandingMatrixRunner.trackers(0),new CheckPoints());
   System.out.printf(java.util.Locale.ROOT,"%d,%d,%d,%d%n",axis,target,visual,axis==0?body.xy:body.zy);
  }
 }
}
