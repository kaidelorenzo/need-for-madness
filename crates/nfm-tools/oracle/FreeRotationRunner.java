// Freeze geometry/relative wheel rates above every surface for one original update.
class FreeRotationRunner {
 public static void main(String[] args) {
  System.out.println("axis,angle,difference,turn,vy0,vy1,vy2,vy3,body_y");
  for(int axis:new int[]{0,1})for(int angle:new int[]{3,10,30,53,60,85})
   for(int difference:new int[]{-400,-185,-20,0,40}) {
    Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
    ContO body=CandidateRepairRunner.initialize(mad,"skin");body.y=-10000;
    if(axis==0){body.zy=mad.pzy=angle;}else{body.xy=mad.pxy=angle;}
    java.util.Arrays.fill(mad.scy,135);
    for(int k=0;k<4;k++)if(axis==0?k>=2:(k==1||k==3))mad.scy[k]+=difference;
    mad.drive(new Control(),body,CandidateRepairRunner.trackers("skin"),new CheckPoints());
    int turn=(axis==0?mad.pzy:mad.pxy)-angle;
    System.out.println(axis+","+angle+","+difference+","+turn+","+mad.scy[0]+","+mad.scy[1]+","+mad.scy[2]+","+mad.scy[3]+","+body.y);
   }
 }
}
