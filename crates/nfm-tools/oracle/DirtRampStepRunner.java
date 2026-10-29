// The five authored dramp15.rad trackers at (0,250,9000), independent of Rust.
class DirtRampStepRunner {
 public static void main(String[] args)throws Exception {
  Trackers t=new Trackers();t.nt=5;t.sect=new int[][][]{{{0,1,2,3,4}}};
  int[][] values={{0,-185,9000,0,0,700,200,600},{-600,250,9000,90,0,200,100,1700},
   {600,250,9000,-90,0,200,100,1700},{0,33,7648,0,-15,700,550,811},{0,33,10352,0,15,700,550,811}};
  for(int i=0;i<5;i++){int[] v=values[i];t.x[i]=v[0];t.y[i]=v[1];t.z[i]=v[2];t.xy[i]=v[3];t.zy[i]=v[4];t.radx[i]=v[5];t.rady[i]=v[6];t.radz[i]=v[7];t.dam[i]=1;}
  RampStepRunner.run(args,t);
 }
}
