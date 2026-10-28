// Hold incoming velocity fixed while varying the gap sampled by Java's first
// impact update. This measures source contact-phase sensitivity, not a new solver.
class LandingPhaseRunner {
 public static void main(String[] args) {
  System.out.println("gap,first_roll,last_initial_roll,mean_upward_velocity,clearance_cm,roll_travel");
  for(int gap:new int[]{14,30,60,88,110,137,142}) {
   Medium m=new Medium();Mad mad=new Mad(new CarDefine(),m,new Record(),new xtGraphics(),0);
   ContO body=new ContO();body.m=m;body.y=180-gap;body.xy=mad.pxy=90;mad.power=98;
   mad.forca=((float)Math.sqrt(body.keyz[0]*body.keyz[0]+body.keyx[0]*body.keyx[0])+(float)Math.sqrt(body.keyz[1]*body.keyz[1]+body.keyx[1]*body.keyx[1])+(float)Math.sqrt(body.keyz[2]*body.keyz[2]+body.keyx[2]*body.keyx[2])+(float)Math.sqrt(body.keyz[3]*body.keyz[3]+body.keyx[3]*body.keyx[3]))/10000.0f*(float)(mad.cd.bounce[0]-0.3);
   java.util.Arrays.fill(mad.scy,136.0f);
   Trackers t=new Trackers();t.sect=new int[1][1][0];
   boolean started=false,departed=false,complete=false;boolean[] reflected=new boolean[4];
   int first=0,last=0;float upward=0;double clearance=0,travel=0;
   for(int frame=0;frame<100;frame++) {
    int before=mad.pxy;boolean allBefore=all(reflected);mad.power=98;
    mad.drive(new Control(),body,t,new CheckPoints());
    if(!started&&mad.wtouch){started=true;first=mad.pxy;}
    if(!started)continue;
    travel+=Math.abs(Math.floorMod(mad.pxy-before+180,360)-180);
    for(int wheel=0;wheel<4;wheel++)reflected[wheel]|=mad.scy[wheel]<0;
    if(!allBefore&&all(reflected)) {
     last=before;upward=-(mad.scy[0]+mad.scy[1]+mad.scy[2]+mad.scy[3])/4.0f;
    }
    double roll=mad.pxy*Math.PI/180.0;
    int support=mad.capsized?mad.cd.flipy[0]+mad.squash:body.grat;
    double lowest=Double.NEGATIVE_INFINITY;
    for(int x:body.keyx)lowest=Math.max(lowest,body.y+x*Math.sin(roll)+support*Math.cos(roll));
    clearance=Math.max(clearance,250-lowest);
    if(departed&&mad.wtouch){complete=true;break;}
    departed|=all(reflected)&&!mad.wtouch;
   }
   if(!complete)throw new AssertionError("incomplete phase case "+gap);
   System.out.printf(java.util.Locale.ROOT,"%d,%d,%d,%.6f,%.6f,%.6f%n",gap,first,last,upward,clearance,travel);
  }
 }
 static boolean all(boolean[] values){for(boolean v:values)if(!v)return false;return true;}
}
