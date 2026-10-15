// Predicates are extracted verbatim from Mad.drive, not restated for this adapter.
class RulesRunner {
 public static void main(String[] args) {
  CheckPoints cp=new CheckPoints();cp.x[0]=100;cp.y[0]=250;cp.z[0]=200;
  cp.fx[0]=100;cp.fy[0]=0;cp.fz[0]=200;
  Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
  ContO body=new ContO();
  for(int[] pos:new int[][]{{100,206,200},{799,206,259},{800,206,259},{100,349,200},
    {100,350,200},{100,-550,200},{100,-549,200},{100,206,260},{299,499,200},
    {300,499,200},{100,500,200},{-401,-99,200},{100,0,399},{100,0,400}}) {
   for(float velocity:new float[]{0.0f,20.0f,-20.0f,80.5f}) {
    body.x=pos[0];body.y=pos[1];body.z=pos[2];
    java.util.Arrays.fill(mad.scx,velocity);java.util.Arrays.fill(mad.scz,velocity);
    System.out.printf("%d,%d,%d,%08x,%d,%d,%d,%d%n",body.x,body.y,body.z,
     Float.floatToRawIntBits(velocity),mad.testCheckpointZ(body,cp)?1:0,mad.testCheckpointX(body,cp)?1:0,
     mad.testRepairZ(body,cp)?1:0,mad.testRepairX(body,cp)?1:0);
   }
  }
 }
}
