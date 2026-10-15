class CollisionRunner{
public static void main(String[] args){
 Medium m=new Medium();xtGraphics xt=new xtGraphics();xt.multion=1;xt.lan=true;xt.isbot[0]=true;xt.isbot[1]=true;
 Mad a=new Mad(new CarDefine(),m,new Record(),xt,0),b=new Mad(new CarDefine(),m,new Record(),xt,1);
 a.power=98;b.power=75;a.speed=120;b.speed=-45;
 ContO c=new ContO(),d=new ContO();c.m=m;d.m=m;d.x=-180;d.z=80;d.xz=45;
 for(int k=0;k<4;k++){a.scx[k]=40+k*3;a.scz[k]=120-k*4;b.scx[k]=-20+k*2;b.scz[k]=-30-k*3;}
 for(int step=0;step<12;step++){
  a.colide(c,b,d);b.colide(d,a,c);
  System.out.printf("%d,%d,%d,%d",a.dominate[1]?1:0,a.caught[1]?1:0,b.dominate[0]?1:0,b.caught[0]?1:0);
  for(Mad car:new Mad[]{a,b})for(float[] axis:new float[][]{car.scx,car.scy,car.scz})for(float v:axis)System.out.printf(",%08x",Float.floatToRawIntBits(v));
  System.out.println();
 }
}
}
