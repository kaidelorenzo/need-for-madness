// One frozen partial-contact update: the rear axle is supported, the front
// axle is clear, and the source's historical full-driving latch is set.
class PartialSupportRunner {
 static ContO initialize(Mad mad) {
  ContO body=new ContO();body.m=mad.m;body.x=body.z=0;body.y=169;
  body.zy=mad.pzy=15;mad.power=98;
  mad.mtouch=mad.wtouch=mad.gtouch=true;mad.cntouch=11;
  return body;
 }
 public static void main(String[] args) {
  CarDefine cd=new CarDefine();Mad traced=new TracedMad(cd,new Medium());
  Mad plain=new Mad(cd,new Medium(),new Record(),new xtGraphics(),0);
  ContO body=initialize(traced),controlBody=initialize(plain);
  Trackers trackers=LandingMatrixRunner.trackers(0);
  trackers.nt=1;trackers.x[0]=trackers.z[0]=0;trackers.y[0]=250;
  trackers.radx[0]=trackers.radz[0]=1000;trackers.rady[0]=100;
  trackers.skd[0]=0;trackers.dam[0]=1;trackers.sect=new int[][][]{{{0}}};
  CheckPoints checkpoints=new CheckPoints();
  System.out.println("tick,stage,roll,pitch,x,y,z,vy0,vy1,vy2,vy3,x0,x1,x2,x3,y0,y1,y2,y3,z0,z1,z2,z3,full,contact");
  LandingStepRunner.tick=1;LandingStepRunner.sample("entry",traced,body,null);
  traced.drive(new Control(),body,trackers,checkpoints);
  traced.sourceStunts(new Control(),body,checkpoints);
  LandingStepRunner.sample("final",traced,body,null);
  plain.drive(new Control(),controlBody,trackers,checkpoints);
  plain.sourceStunts(new Control(),controlBody,checkpoints);
  if(traced.pxy!=plain.pxy||traced.pzy!=plain.pzy||body.x!=controlBody.x||body.y!=controlBody.y||body.z!=controlBody.z||!java.util.Arrays.equals(traced.scy,plain.scy)||traced.mtouch!=plain.mtouch||traced.wtouch!=plain.wtouch)
   throw new AssertionError("observation altered source state");
 }
}
