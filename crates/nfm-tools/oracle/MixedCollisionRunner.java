class MixedCollisionRunner {
 public static void main(String[] args) {
  for(int scenario=0;scenario<3;scenario++) {
   Medium m=new Medium();xtGraphics xt=new xtGraphics();xt.multion=1;xt.lan=true;xt.isbot[0]=true;xt.isbot[1]=true;
   Mad a=new Mad(new CarDefine(),m,new Record(),xt,0),b=new Mad(new CarDefine(),m,new Record(),xt,1);
   a.cn=0;b.cn=1;a.power=scenario==2?0:98;b.power=scenario==2?0:75;
   a.speed=scenario==2?1:120;b.speed=scenario==2?1:-45;a.capsized=scenario==1;
   ContO c=new ContO(),d=new ContO();c.m=m;d.m=m;d.x=-180;d.z=80;d.xz=45;
   d.keyx=new int[]{-80,80,-80,80};d.keyz=new int[]{70,70,-170,-170};d.grat=60;
   c.npl=1;d.npl=1;
   c.p=new Plane[]{new Plane(new int[]{-65,-40,-65},new int[]{-50,-44,-50},new int[]{55,55,80})};
   d.p=new Plane[]{new Plane(new int[]{-80,-55,-80},new int[]{-50,-44,-50},new int[]{70,70,95})};
   for(int k=0;k<4;k++){a.scx[k]=40+k*3;a.scz[k]=120-k*4;b.scx[k]=-20+k*2;b.scz[k]=-30-k*3;}
   for(int step=0;step<12;step++) {
    a.colide(c,b,d);b.colide(d,a,c);
    System.out.printf("%d,%d,%d,%d,%d",scenario,a.dominate[1]?1:0,a.caught[1]?1:0,b.dominate[0]?1:0,b.caught[0]?1:0);
    for(Mad car:new Mad[]{a,b})for(float[] axis:new float[][]{car.scx,car.scy,car.scz})for(float v:axis)System.out.printf(",%08x",Float.floatToRawIntBits(v));
    for(Mad car:new Mad[]{a,b})System.out.printf(",%d,%d,%d",car.hitmag,car.squash,car.nbsq);
    for(ContO car:new ContO[]{c,d})for(Plane p:car.p)for(int k=0;k<p.n;k++)System.out.printf(",%d,%d,%d",p.ox[k],p.oy[k],p.oz[k]);
    System.out.println();
   }
  }
 }
}
