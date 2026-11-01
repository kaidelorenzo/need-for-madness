// One original movement update, isolating the horizontal five-unit skin.
class ContactSkinRunner {
 public static void main(String[] args) {
  System.out.println("surface,gap,initial_vy,body_y,final_vy,contact,full");
  for(int surface:new int[]{250,-250})for(int gap:new int[]{0,2,5,6,10})
   for(int velocity:new int[]{-60,-20,-12,-11,-10,-7,0,20,93}) {
    Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
    ContO body=CandidateRepairRunner.initialize(mad,"skin");
    body.y=surface-body.grat-gap;
    java.util.Arrays.fill(mad.scy,velocity);
    Trackers trackers=CandidateRepairRunner.trackers("skin");
    if(surface!=250) {
     trackers=CandidateRepairRunner.trackers("stale");
     trackers.y[0]=surface;trackers.xy[0]=trackers.zy[0]=0;
     trackers.radx[0]=trackers.radz[0]=10000;
    }
    mad.drive(new Control(),body,trackers,new CheckPoints());
    System.out.println(surface+","+gap+","+velocity+","+body.y+","+mad.scy[0]+","+(mad.wtouch?1:0)+","+(mad.mtouch?1:0));
   }
 }
}
