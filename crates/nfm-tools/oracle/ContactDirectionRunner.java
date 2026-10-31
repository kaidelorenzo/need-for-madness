// Integer-normalized state immediately before the saved ordinary-path contact
// turns away from its projected patch. Compare traced and plain source execution.
class ContactDirectionRunner {
 static ContO initialize(Mad mad) {
  ContO body=new ContO();body.m=mad.m;body.x=0;body.y=169;body.z=1325;
  body.zy=mad.pzy=25;mad.power=98;mad.wtouch=true;
  mad.scy=new float[]{-15.467069f,-15.467069f,-7.1810207f,-7.1810207f};
  return body;
 }
 public static void main(String[] args) {
  CarDefine cd=new CarDefine();Mad traced=new TracedMad(cd,new Medium());
  Mad plain=new Mad(cd,new Medium(),new Record(),new xtGraphics(),0);
  ContO body=initialize(traced),controlBody=initialize(plain);
  Trackers trackers=LandingMatrixRunner.trackers(0);CheckPoints checkpoints=new CheckPoints();
  System.out.println("tick,stage,roll,pitch,x,y,z,vy0,vy1,vy2,vy3,x0,x1,x2,x3,y0,y1,y2,y3,z0,z1,z2,z3,full,contact");
  LandingStepRunner.tick=1;LandingStepRunner.sample("entry",traced,body,null);
  traced.drive(new Control(),body,trackers,checkpoints);traced.sourceStunts(new Control(),body,checkpoints);
  LandingStepRunner.sample("final",traced,body,null);
  plain.drive(new Control(),controlBody,trackers,checkpoints);plain.sourceStunts(new Control(),controlBody,checkpoints);
  if(traced.pxy!=plain.pxy||traced.pzy!=plain.pzy||body.x!=controlBody.x||body.y!=controlBody.y||body.z!=controlBody.z||!java.util.Arrays.equals(traced.scy,plain.scy))throw new AssertionError("observation altered source state");
 }
}
