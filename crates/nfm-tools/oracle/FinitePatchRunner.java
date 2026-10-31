// Isolate finite raised support using the unmodified extracted Mad.drive.
class FinitePatchRunner {
 public static void main(String[] args) {
  Medium medium=new Medium();
  Mad mad=new Mad(new CarDefine(),medium,new Record(),new xtGraphics(),0);
  ContO body=new ContO();body.m=medium;body.x=body.z=0;body.y=-350;
  body.xy=mad.pxy=-30;mad.power=98;
  java.util.Arrays.fill(mad.scy,40);
  Trackers trackers=new Trackers();trackers.nt=1;trackers.sect=new int[][][]{{{0}}};
  trackers.x[0]=80;trackers.y[0]=-250;trackers.radx[0]=20;
  trackers.rady[0]=trackers.radz[0]=1000;trackers.dam[0]=1;
  System.out.println("tick,roll,pitch,x,y,z,vy0,vy1,vy2,vy3,y0,y1,y2,y3,full,contact");
  for(int tick=1;tick<=6;tick++) {
   mad.drive(new Control(),body,trackers,new CheckPoints());
   StringBuilder row=new StringBuilder(tick+","+mad.pxy+","+mad.pzy+","+body.x+","+body.y+","+body.z);
   for(float v:mad.scy)row.append(',').append(v);
   for(float y:LandingStepRunner.points(mad,body)[1])row.append(',').append(y);
   row.append(',').append(mad.mtouch?1:0).append(',').append(mad.wtouch?1:0);
   System.out.println(row);
  }
 }
}
