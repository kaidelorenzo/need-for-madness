// Vary only initial clearance, without moving a car after an impact. This runs
// unmodified Mad.drive/sourceStunts; observations do not replace response code.
class LandingTimingSweepRunner {
 static final int LIMIT=42;
 static class Result {
  int contact,up,last;
  int upDelay(){return up==0||contact==0?-1:up-contact;}
  int lastDelay(){return last==0||contact==0?-1:last-contact;}
 }
 static Result run(ModelRunner model,String path,int roll,int pitch,int descent,int spread,int gap) {
  Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
  String[] init={path,""+descent,"240",""+LIMIT,""+roll,""+pitch,""+gap,"0","0",""+spread};
  ContO body=LandingStepRunner.initialize(mad,model,init);
  Trackers trackers=LandingMatrixRunner.trackers(0);CheckPoints checkpoints=new CheckPoints();
  Result r=new Result();int seen=0;
  for(int tick=1;tick<=LIMIT;tick++) {
   LandingVisualRunner.advance(mad,body,trackers,checkpoints);
   if(r.contact==0&&mad.wtouch)r.contact=tick;
   float mean=0;for(int k=0;k<4;k++){mean+=mad.scy[k];if(mad.scy[k]<0)seen|=1<<k;}
   if(r.up==0&&mean<0)r.up=tick;
   if(r.last==0&&seen==15)r.last=tick;
  }
  return r;
 }
 public static void main(String[] args)throws Exception {
  ModelRunner model=new ModelRunner();try(java.io.PrintStream sink=new java.io.PrintStream(java.io.OutputStream.nullOutputStream())){model.output=sink;model.run(args[0]);}
  System.out.println("roll,pitch,descent,spread,cases,incomplete,min_up_delay,max_up_delay,worst_up_gap,min_last_negative_delay,max_last_negative_delay,worst_last_gap,max_adjacent_last_change,adjacent_left_gap");
  for(int[] angle:new int[][]{{0,55},{20,65},{40,25},{-30,30}})
   for(int descent:new int[]{60,125,220})for(int spread:new int[]{0,30}) {
    int incomplete=0,minUp=LIMIT,maxUp=-1,upGap=0,minLast=LIMIT,maxLast=-1,lastGap=0,adjacent=0,left=0;
    Result previous=null;
    for(int gap=1;gap<=240;gap++) {
     Result r=run(model,args[0],angle[0],angle[1],descent,spread,gap);
     if(r.upDelay()<0||r.lastDelay()<0)incomplete++;
     if(r.upDelay()>=0&&r.upDelay()<minUp)minUp=r.upDelay();
     if(r.upDelay()>maxUp){maxUp=r.upDelay();upGap=gap;}
     if(r.lastDelay()>=0&&r.lastDelay()<minLast)minLast=r.lastDelay();
     if(r.lastDelay()>maxLast){maxLast=r.lastDelay();lastGap=gap;}
     if(previous!=null&&previous.lastDelay()>=0&&r.lastDelay()>=0) {
      int jump=Math.abs(r.lastDelay()-previous.lastDelay());
      if(jump>adjacent){adjacent=jump;left=gap-1;}
     }
     previous=r;
    }
    System.out.println(angle[0]+","+angle[1]+","+descent+","+spread+",240,"+incomplete+","+minUp+","+maxUp+","+upGap+","+minLast+","+maxLast+","+lastGap+","+adjacent+","+left);
   }
 }
}
