// Isolate Java's flat-contact classification from its presentation follower.
// Every probe reaches the floor; equal outgoing channels suppress compression.
class GroundSnapRunner {
 public static void main(String[] args) {
  System.out.println("axis,initial_physical,initial_visual,physical,visual,full,vy0,vy1,vy2,vy3");
  for(int axis=0;axis<2;axis++)for(int physical:new int[]{5,175,185,355})for(int visual:new int[]{5,89,135}) {
   Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
   ContO body=new ContO();body.m=mad.m;body.y=300;mad.power=98;
   if(axis==0){mad.pxy=physical;body.xy=visual;}else{mad.pzy=physical;body.zy=visual;}
   java.util.Arrays.fill(mad.scy,20);
   mad.drive(new Control(),body,LandingMatrixRunner.trackers(0),new CheckPoints());
   System.out.printf(java.util.Locale.ROOT,"%d,%d,%d,%d,%d,%d,%s,%s,%s,%s%n",axis,physical,visual,axis==0?mad.pxy:mad.pzy,axis==0?body.xy:body.zy,mad.mtouch?1:0,mad.scy[0],mad.scy[1],mad.scy[2],mad.scy[3]);
  }
 }
}
