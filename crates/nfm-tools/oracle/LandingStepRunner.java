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
 // Optional diagnostic arguments: model descent forward ticks roll pitch gap surface inputBits velocitySpread.
 // With only the model argument, the checked-in source fixture is unchanged.
 static ContO initialize(Mad mad,ModelRunner model,String[] args) {
  ContO body=new ContO();body.m=mad.m;body.x=body.y=body.z=0;body.keyx=model.keyx.clone();body.keyz=model.keyz.clone();body.grat=model.ground;body.maxR=model.maxR;
  body.xy=mad.pxy=args.length>4?Integer.parseInt(args[4]):40;
  body.zy=mad.pzy=args.length>5?Integer.parseInt(args[5]):25;mad.power=98;
  java.util.Arrays.fill(mad.scy,args.length>1?Float.parseFloat(args[1]):80);
  float spread=args.length>9?Float.parseFloat(args[9]):0;
  for(int k=0;k<4;k++)mad.scy[k]+=k<2?-spread:spread;
  mad.speed=args.length>2?Float.parseFloat(args[2]):0;
  java.util.Arrays.fill(mad.scz,mad.speed);
  float distance=0;for(int k=0;k<4;k++)distance+=(float)Math.sqrt(body.keyz[k]*body.keyz[k]+body.keyx[k]*body.keyx[k]);
  mad.forca=distance/10000.0f*(float)(mad.cd.bounce[0]-0.3);
  LandingMatrixRunner.Sample zero=new LandingMatrixRunner.Sample(mad,body);double clearance=Double.POSITIVE_INFINITY;
  LandingMatrixRunner.Plane plane=new LandingMatrixRunner.Plane(args.length>7?Integer.parseInt(args[7]):0);
  for(double[] point:zero.points)clearance=Math.min(clearance,plane.clearance(point));
  body.y=(int)Math.floor((clearance-(args.length>6?Double.parseDouble(args[6]):75))/Math.cos(Math.toRadians(plane.angle)));return body;
 }
 static Control controls(int bits) {
  Control c=new Control();c.up=(bits&1)!=0;c.down=(bits&2)!=0;c.left=(bits&4)!=0;c.right=(bits&8)!=0;c.handb=(bits&16)!=0;return c;
 }
 public static void main(String[] args)throws Exception {
  ModelRunner model=new ModelRunner();try(java.io.PrintStream sink=new java.io.PrintStream(java.io.OutputStream.nullOutputStream())){model.output=sink;model.run(args[0]);}
  CarDefine cd=new CarDefine();Mad traced=new TracedMad(cd,new Medium());Mad plain=new Mad(cd,new Medium(),new Record(),new xtGraphics(),0);
  ContO body=initialize(traced,model,args),controlBody=initialize(plain,model,args);
  Trackers trackers=LandingMatrixRunner.trackers(args.length>7?Integer.parseInt(args[7]):0);CheckPoints checkpoints=new CheckPoints();
  System.out.println("tick,stage,roll,pitch,x,y,z,vy0,vy1,vy2,vy3,x0,x1,x2,x3,y0,y1,y2,y3,z0,z1,z2,z3,full,contact");
  for(tick=1;tick<=(args.length>3?Integer.parseInt(args[3]):12);tick++) {
   int bits=args.length>8?Integer.parseInt(args[8]):0;Control control=controls(bits);Control plainControl=controls(bits);traced.power=plain.power=98;sample("entry",traced,body,null);
   traced.drive(control,body,trackers,checkpoints);traced.sourceStunts(control,body,checkpoints);sample("final",traced,body,null);
   plain.drive(plainControl,controlBody,trackers,checkpoints);plain.sourceStunts(plainControl,controlBody,checkpoints);
   if(traced.pxy!=plain.pxy||traced.pzy!=plain.pzy||body.x!=controlBody.x||body.y!=controlBody.y||body.z!=controlBody.z||!java.util.Arrays.equals(traced.scy,plain.scy)||traced.mtouch!=plain.mtouch||traced.wtouch!=plain.wtouch)throw new AssertionError("observation altered source state at "+tick);
  }
 }
}
