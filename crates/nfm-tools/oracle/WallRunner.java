// Executes the four actual Mad.drive wall branches extracted by nfm-tools.
class WallRunner {
 public static void main(String[] args) {
  for(int slot:new int[]{0,8,11})for(int normal=0;normal<4;normal++)for(int scenario=0;scenario<7;scenario++) {
   Medium random=new Medium();Mad mad=new Mad(new CarDefine(),random,new Record(),new xtGraphics(),0);mad.cn=slot;
   ContO body=new ContO();body.m=random;body.x=0;body.z=0;
   body.npl=2;body.p=new Plane[]{new Plane(new int[]{-65,-65,-40,-40},new int[]{-50,-44,-50,-44},new int[]{55,80,55,80}),new Plane(new int[]{-65,-40,-65,-40},new int[]{-60,-60,-50,-50},new int[]{55,55,80,80})};
   if(scenario==2)body.xz=35;if(scenario==3)body.xy=180;if(scenario==4){body.xy=40;body.zy=60;}
   boolean grounded=scenario<2||scenario>=5;mad.mtouch=grounded;
   int sign=normal%2==0?1:-1;boolean zaxis=normal<2;
   int radius=scenario>=5?287:100;int boundary=-sign*radius;
   float velocity=sign*(scenario==1?0.5f:scenario==2?20:scenario==3?60:scenario==4?80:scenario==5?-10:scenario==6?0:100);
   float[] positions={boundary+sign*10,boundary+sign*20,boundary-sign*30,boundary-sign*50};
   for(int k=0;k<4;k++){mad.scx[k]=zaxis?200:velocity;mad.scz[k]=zaxis?velocity:200;}
   Trackers t=new Trackers();t.nt=1;t.radx[0]=zaxis?1000:radius;t.radz[0]=zaxis?radius:1000;t.xy[0]=zaxis?0:sign*90;t.zy[0]=zaxis?sign*90:0;
   t.skd[0]=scenario%3==0?0:scenario%3==1?2:5;t.dam[0]=scenario==1?400:3;
   Control control=new Control();float[] x=zaxis?new float[4]:positions,z=zaxis?positions:new float[4];
   mad.sourceWall(control,body,t,0,x,z,new float[]{250,250,250,250},grounded);
   System.out.printf("%d,%d,%d",slot,normal,scenario);
   for(float value:positions)System.out.printf(",%08x",Float.floatToRawIntBits(value));
   for(float[] values:new float[][]{mad.scx,mad.scy,mad.scz})for(float value:values)System.out.printf(",%08x",Float.floatToRawIntBits(value));
   System.out.printf(",%d,%d,%d",mad.hitmag,mad.skid,control.wall);
   for(Plane p:body.p)for(int k=0;k<p.n;k++)System.out.printf(",%d,%d,%d",p.ox[k],p.oy[k],p.oz[k]);
   System.out.printf(",%08x%n",Float.floatToRawIntBits(random.random()));
  }
 }
}
