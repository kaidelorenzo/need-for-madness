// Sampled manifestation of neutral landings using unmodified Mad.drive and
// sourceStunts. Counts endpoint mean-direction reversals, not subjective glitches.
class LandingManifestationRunner {
 static final int LIMIT=42;
 static String timelineName=null;
 static void timeline(int tick,Mad mad,ContO body) {
  if(timelineName==null)return;
  System.out.println(timelineName+","+tick+","+mad.pxy+","+mad.pzy+","+body.xy+","+body.zy+","+body.y+","+mean(LandingStepRunner.points(mad,body)[1])+","+mad.scy[0]+","+mad.scy[1]+","+mad.scy[2]+","+mad.scy[3]+","+(mad.wtouch?1:0)+","+(mad.mtouch?1:0));
 }
 static float mean(float[] v){return (v[0]+v[1]+v[2]+v[3])/4;}
 static void run(ModelRunner model,String path,int roll,int pitch,int descent,int spread,int gap) {
  Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
  String[] init={path,""+descent,"240",""+LIMIT,""+roll,""+pitch,""+gap,"0","0",""+spread};
  ContO body=LandingStepRunner.initialize(mad,model,init);
  Trackers trackers=LandingMatrixRunner.trackers(0);CheckPoints checkpoints=new CheckPoints();
  int contact=0,up=0,lastUp=0,all=0,reversals=0,seen=0;
  float previous=mean(mad.scy),firstMean=0,lastMean=0,centroidAtUp=0,peak=0;
  int endRoll=0,endPitch=0,viewRoll=0,viewPitch=0;
  timeline(0,mad,body);
  for(int tick=1;tick<=LIMIT;tick++) {
   LandingVisualRunner.advance(mad,body,trackers,checkpoints);
   float current=mean(mad.scy),centroid=mean(LandingStepRunner.points(mad,body)[1]);
   if(contact==0&&mad.wtouch)contact=tick;
   if(all==0) {
    if(previous>=0&&current<0) {
     reversals++;lastUp=tick;lastMean=current;
     if(up==0){up=tick;firstMean=current;centroidAtUp=centroid;}
    }
    for(int k=0;k<4;k++)if(mad.scy[k]<0)seen|=1<<k;
    if(seen==15){all=tick;endRoll=mad.pxy;endPitch=mad.pzy;viewRoll=body.xy;viewPitch=body.zy;}
   }
   if(up!=0)peak=Math.max(peak,centroidAtUp-centroid);
   previous=current;timeline(tick,mad,body);
  }
  if(timelineName==null)System.out.println(roll+","+pitch+","+descent+","+spread+","+gap+","+contact+","+up+","+lastUp+","+all+","+reversals+","+firstMean+","+lastMean+","+peak+","+endRoll+","+endPitch+","+viewRoll+","+viewPitch);
 }
 public static void main(String[] args)throws Exception {
  ModelRunner model=new ModelRunner();try(java.io.PrintStream sink=new java.io.PrintStream(java.io.OutputStream.nullOutputStream())){model.output=sink;model.run(args[0]);}
  if(args.length>1) {
   System.out.println("case,tick,roll,pitch,view_roll,view_pitch,origin_y,centroid_y,v0,v1,v2,v3,contact,full");
   timelineName="phase101";run(model,args[0],40,25,60,30,101);
   timelineName="combined75";run(model,args[0],20,65,125,30,75);
   timelineName="high2000";run(model,args[0],20,65,125,30,2000);return;
  }
  System.out.println("roll,pitch,descent,spread,gap,contact,first_up,last_up,last_first_negative,reversals,first_mean,last_mean,peak_rise,end_roll,end_pitch,view_roll,view_pitch");
  for(int[] c:new int[][]{{0,55,60,0},{40,25,60,30},{20,65,125,30}})
   for(int gap=1;gap<=240;gap++)run(model,args[0],c[0],c[1],c[2],c[3],gap);
  run(model,args[0],20,65,125,30,2000);
 }
}
