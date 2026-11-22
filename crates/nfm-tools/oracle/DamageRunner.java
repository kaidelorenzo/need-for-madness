class DamageRunner {
public static void main(String[] args){
 boolean wear=args.length>0&&args[0].equals("wear");
 Medium m=new Medium();Mad mad=new Mad(new CarDefine(),m,new Record(),new xtGraphics(),0);
 ContO c=new ContO();c.m=m;c.npl=2;c.p=new Plane[]{new Plane(new int[]{-65,-65,-40,-40},new int[]{-50,-44,-50,-44},new int[]{55,80,55,80}),new Plane(new int[]{-65,-40,-65,-40},new int[]{-60,-60,-50,-50},new int[]{55,55,80,80})};
 for(int step=0;step<36;step++){
  int axis=step%3;float force=step%4==0?-380.25f:480.5f;
  c.xz=step*13;c.xy=step>=18?180:step*5;c.zy=step>=18?0:step*3;mad.mtouch=step%2==0;
  if(axis==0)mad.regx(0,force,c);if(axis==1)mad.regy(0,Math.abs(force),c);if(axis==2)mad.regz(0,force,c);
  if(wear){System.out.printf("%d,%d,%d%n",step,c.p[0].bfase,c.p[1].bfase);continue;}
  System.out.printf("%d,%08x,%d,%d,%d,%d,%d,%d,%d",axis,Float.floatToRawIntBits(force),c.xz,c.xy,c.zy,mad.mtouch?1:0,mad.hitmag,mad.squash,mad.nbsq);
  for(Plane p:c.p)for(int i=0;i<p.n;i++)System.out.printf(",%d,%d,%d",p.ox[i],p.oy[i],p.oz[i]);
  System.out.println();
 }
}
}
