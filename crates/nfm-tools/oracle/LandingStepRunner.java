// Flat, neutral, slanted Tornado landing. The traced subclass executes the exact
// extracted drive with observation calls inserted between its solver phases.
class LandingStepRunner {
 static int tick;
 static void sample(String stage,Mad mad,ContO body,float[][] points) {
  if(points==null)points=points(mad,body);
  StringBuilder row=new StringBuilder(tick+","+stage+","+mad.pxy+","+mad.pzy+","+body.x+","+body.y+","+body.z);
  for(float v:mad.scy)row.append(',').append(v);
  for(float[] axis:points)for(float v:axis)row.append(',').append(v);
  row.append(',').append(mad.mtouch?1:0).append(',').append(mad.wtouch?1:0);
  System.out.println(row);
 }
 static float[][] points(Mad mad,ContO body) {
  float[] x=new float[4],y=new float[4],z=new float[4];
  int offset=mad.capsized?mad.cd.flipy[mad.cn]+mad.squash:body.grat;
  for(int k=0;k<4;k++){x[k]=body.x+body.keyx[k];y[k]=body.y+offset;z[k]=body.z+body.keyz[k];}
  mad.rot(x,y,body.x,body.y,mad.pxy,4);mad.rot(y,z,body.y,body.z,mad.pzy,4);mad.rot(x,z,body.x,body.z,body.xz,4);
  return new float[][]{x,y,z};
 }
 static ContO initialize(Mad mad,ModelRunner model) {
  ContO body=new ContO();body.m=mad.m;body.x=body.y=body.z=0;body.keyx=model.keyx.clone();body.keyz=model.keyz.clone();body.grat=model.ground;body.maxR=model.maxR;
  body.xy=mad.pxy=40;body.zy=mad.pzy=25;mad.power=98;
  java.util.Arrays.fill(mad.scy,80);
  float distance=0;for(int k=0;k<4;k++)distance+=(float)Math.sqrt(body.keyz[k]*body.keyz[k]+body.keyx[k]*body.keyx[k]);
  mad.forca=distance/10000.0f*(float)(mad.cd.bounce[0]-0.3);
  LandingMatrixRunner.Sample zero=new LandingMatrixRunner.Sample(mad,body);double clearance=Double.POSITIVE_INFINITY;
  for(double[] point:zero.points)clearance=Math.min(clearance,250-point[1]);
  body.y=(int)Math.floor(clearance-75);return body;
 }
 public static void main(String[] args)throws Exception {
  ModelRunner model=new ModelRunner();try(java.io.PrintStream sink=new java.io.PrintStream(java.io.OutputStream.nullOutputStream())){model.output=sink;model.run(args[0]);}
  CarDefine cd=new CarDefine();Mad traced=new TracedMad(cd,new Medium());Mad plain=new Mad(cd,new Medium(),new Record(),new xtGraphics(),0);
  ContO body=initialize(traced,model),controlBody=initialize(plain,model);
  Trackers trackers=LandingMatrixRunner.trackers(0);CheckPoints checkpoints=new CheckPoints();
  System.out.println("tick,stage,roll,pitch,x,y,z,vy0,vy1,vy2,vy3,x0,x1,x2,x3,y0,y1,y2,y3,z0,z1,z2,z3,full,contact");
  for(tick=1;tick<=12;tick++) {
   Control control=new Control();Control plainControl=new Control();traced.power=plain.power=98;sample("entry",traced,body,null);
   traced.drive(control,body,trackers,checkpoints);traced.sourceStunts(control,body,checkpoints);sample("final",traced,body,null);
   plain.drive(plainControl,controlBody,trackers,checkpoints);plain.sourceStunts(plainControl,controlBody,checkpoints);
   if(traced.pxy!=plain.pxy||traced.pzy!=plain.pzy||body.x!=controlBody.x||body.y!=controlBody.y||body.z!=controlBody.z||!java.util.Arrays.equals(traced.scy,plain.scy)||traced.mtouch!=plain.mtouch||traced.wtouch!=plain.wtouch)throw new AssertionError("observation altered source state at "+tick);
  }
 }
}
