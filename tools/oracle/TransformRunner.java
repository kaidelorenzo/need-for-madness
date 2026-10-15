// Executes ContO's unmodified object-placement collision transform.
class TransformRunner {
 Medium m=new Medium();Trackers t=new Trackers();int x=1234,y=250,z=-5678;boolean decor=false;
 void place(TransformModel contO,int n) {
 @@TRANSFORM@@
 }
 public static void main(String[] args) {
  for(int yaw:new int[]{-270,-180,-135,-90,-45,0,45,90,135,180,270}) {
   TransformRunner runner=new TransformRunner();runner.place(new TransformModel(),yaw);
   System.out.print(yaw);
   for(int k=0;k<runner.t.nt;k++)System.out.printf(",%d,%d,%d,%d,%d,%d,%d,%d,%d,%d,%d",
    runner.t.x[k],runner.t.y[k],runner.t.z[k],runner.t.radx[k],runner.t.rady[k],runner.t.radz[k],
    runner.t.xy[k],runner.t.zy[k],runner.t.skd[k],runner.t.dam[k],runner.t.notwall[k]?1:0);
   System.out.println();
  }
 }
}
class TransformModel {
 int tnt=2;int[] txy={15,-90},tzy={-30,0},tx={-123,77},ty={-70,40},tz={456,-62},
 tradx={140,37},trady={80,122},tradz={500,89},skd={2,1},dam={3,1};boolean[] notwall={true,false};
 int[][] tc={{120,120,120},{0,0,0}};
}
