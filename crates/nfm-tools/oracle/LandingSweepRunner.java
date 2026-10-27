// Controlled first impacts against Mad.drive's base floor. No response code is replaced.
// Geometry is the oracle Tornado stub. Speed is downward travel per authored update.
class LandingSweepRunner {
 static final int SAMPLES=64;
 public static void main(String[] args) {
  int[][] angles={{0,0},{15,0},{30,0},{45,0},{60,0},{75,0},{90,0},
   {120,0},{150,0},{180,0},{0,15},{0,30},{0,45},{0,60},{0,75},{0,90},
   {30,30},{60,30},{60,60}};
  System.out.println("roll,pitch,impact_speed,probe_height_span,samples,whole_car,partial,max_rotation,whole_max_rotation");
  for(int[] angle:angles)for(int speed:new int[]{30,60,100,150,200,300,400,600}) {
   int whole=0,partial=0,maxRotation=0,wholeMaxRotation=0;float span=0;
   for(int phase=0;phase<SAMPLES;phase++) {
    Medium m=new Medium();Mad mad=new Mad(new CarDefine(),m,new Record(),new xtGraphics(),0);
    ContO body=new ContO();body.m=m;body.x=0;body.z=0;
    body.xy=mad.pxy=angle[0];body.zy=mad.pzy=angle[1];mad.power=98;
    boolean invertedPitch=angle[1]>90&&angle[1]<270;
    boolean invertedRoll=angle[0]>90&&angle[0]<270;
    int grat=invertedPitch!=invertedRoll?mad.cd.flipy[0]:body.grat;
    float[] x=new float[4],y=new float[4],z=new float[4];
    for(int wheel=0;wheel<4;wheel++){x[wheel]=body.keyx[wheel];y[wheel]=grat;z[wheel]=body.keyz[wheel];}
    mad.rot(x,y,0,0,angle[0],4);mad.rot(y,z,0,0,angle[1],4);
    float low=y[0],high=y[0];for(float v:y){low=Math.min(low,v);high=Math.max(high,v);}span=high-low;
    // Vary the unobserved gap over one full step of incoming travel. Integer
    // origin and exact source rotations are retained, as in the other oracles.
    int gap=1+(int)((speed-2)*(phase+0.5)/SAMPLES);
    body.y=(int)Math.floor(245-high)-gap;
    int expected=0;for(float v:y){
     if(v+body.y>245)throw new AssertionError("fixture starts in contact");
     if(v+body.y+speed>245)expected++;
    }
    java.util.Arrays.fill(mad.scy,speed-7.0f); // drive applies gravity before movement
    Trackers t=new Trackers();t.sect=new int[1][1][0];
    mad.drive(new Control(),body,t,new CheckPoints());
    int reflected=0;for(float v:mad.scy)if(v<0)reflected++;
    if(reflected!=expected||reflected==0)throw new AssertionError("contact setup mismatch");
    int rotation=Math.max(difference(mad.pxy,angle[0]),difference(mad.pzy,angle[1]));
    maxRotation=Math.max(maxRotation,rotation);
    if(reflected==4){
     whole++;wholeMaxRotation=Math.max(wholeMaxRotation,rotation);
     for(float v:mad.scy)if(v!=mad.scy[0])throw new AssertionError("unequal whole-car rebound");
     // Source full-support snapping is separate from impact-driven rotation.
     if(rotation!=0||difference(body.xy,angle[0])!=0||difference(body.zy,angle[1])!=0)
      throw new AssertionError("whole-car impact rotated");
    }else partial++;
   }
   System.out.printf(java.util.Locale.ROOT,"%d,%d,%d,%.3f,%d,%d,%d,%d,%d%n",
    angle[0],angle[1],speed,span,SAMPLES,whole,partial,maxRotation,wholeMaxRotation);
  }
 }
 static int difference(int a,int b){return Math.abs(Math.floorMod(a-b+180,360)-180);}
}
