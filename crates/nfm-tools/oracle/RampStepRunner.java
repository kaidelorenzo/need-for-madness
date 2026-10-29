// Full-throttle Tornado over ramp30.rad, using the extracted drive/stunt code.
// Tracker geometry is the four authored <track> blocks, placed at (0,250,9000).
// Observation-only TracedMad is checked against the uninstrumented source.
class RampStepRunner {
 static Trackers ramp() {
  Trackers t=new Trackers();t.nt=4;t.sect=new int[][][]{{{0,1,2,3}}};
  int[][] values={{0,-38,8900,0,-30,500,300,500},{0,250,9500,0,-90,700,350,200},
    {600,250,9200,-90,0,200,350,400},{-600,250,9200,90,0,200,350,400}};
  for(int i=0;i<4;i++){int[] v=values[i];t.x[i]=v[0];t.y[i]=v[1];t.z[i]=v[2];t.xy[i]=v[3];t.zy[i]=v[4];t.radx[i]=v[5];t.rady[i]=v[6];t.radz[i]=v[7];t.dam[i]=1;}
  return t;
 }
 static ContO initialize(Mad mad,ModelRunner model) {
  ContO body=LandingStepRunner.initialize(mad,model,new String[]{"car","0","282","40","0","0","75"});
  body.x=0;body.y=250-model.ground;body.z=5000;
  mad.xtpower=200;mad.mtouch=true;mad.wtouch=true;
  return body;
 }
 public static void main(String[] args)throws Exception { run(args,ramp()); }
 static void run(String[] args,Trackers trackers)throws Exception {
  ModelRunner model=new ModelRunner();try(java.io.PrintStream sink=new java.io.PrintStream(java.io.OutputStream.nullOutputStream())){model.output=sink;model.run(args[0]);}
  CarDefine cd=new CarDefine();Mad traced=new TracedMad(cd,new Medium());Mad plain=new Mad(cd,new Medium(),new Record(),new xtGraphics(),0);
  ContO body=initialize(traced,model),controlBody=initialize(plain,model);CheckPoints cp=new CheckPoints();
  System.out.println("tick,stage,roll,pitch,x,y,z,vy0,vy1,vy2,vy3,x0,x1,x2,x3,y0,y1,y2,y3,z0,z1,z2,z3,full,contact");
  for(int tick=1;tick<=36;tick++) {
   LandingStepRunner.tick=tick;Control c=new Control(),p=new Control();c.up=p.up=true;
   LandingStepRunner.sample("entry",traced,body,null);traced.drive(c,body,trackers,cp);traced.sourceStunts(c,body,cp);LandingStepRunner.sample("final",traced,body,null);
   plain.drive(p,controlBody,trackers,cp);plain.sourceStunts(p,controlBody,cp);
   if(traced.pxy!=plain.pxy||traced.pzy!=plain.pzy||body.x!=controlBody.x||body.y!=controlBody.y||body.z!=controlBody.z||!java.util.Arrays.equals(traced.scy,plain.scy)||traced.mtouch!=plain.mtouch||traced.wtouch!=plain.wtouch)throw new AssertionError("observation altered ramp state at "+tick);
  }
 }
}
