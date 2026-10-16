// The body of make() is the original seeded ContO pile constructor.
import java.util.Random;
class PileRunner {
 Medium m=new Medium(); Trackers t=new Trackers(); Plane[] p=new Plane[5];
 int x=1234,y=250,z=-5678,maxR,disp,disline=4;
 void make(int n,int n2,int n3) {
 @@PILE@@
 public static void main(String[] args) {
  for(int seed:new int[]{0,318,6112,-5})for(int width:new int[]{2,4,6}) {
   PileRunner pile=new PileRunner();pile.make(seed,width,5);
   System.out.printf("%d,%d,5",seed,width);
   for(Plane p:pile.p)for(int k=0;k<p.n;k++)System.out.printf(",%d,%d,%d",p.ox[k],p.oy[k],p.oz[k]);
   for(int k=0;k<pile.t.nt;k++)System.out.printf(",%d,%d,%d,%d,%d,%d,%d,%d,%d,%d,%d",
    pile.t.x[k],pile.t.y[k],pile.t.z[k],pile.t.radx[k],pile.t.rady[k],pile.t.radz[k],
    pile.t.xy[k],pile.t.zy[k],pile.t.skd[k],pile.t.dam[k],pile.t.notwall[k]?1:0);
   System.out.println();
  }
 }
}
