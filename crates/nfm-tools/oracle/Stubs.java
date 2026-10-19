class Control { boolean left,right,up,down,handb,zyinv;int wall=-1; }
class CheckPoints {boolean haltall=false;int nsp=1,stage=0;
 int[] x=new int[140],y=new int[140],z=new int[140],fx=new int[5],fy=new int[5],fz=new int[5];}
class Record {int powered=0,wasted=0;boolean hcaught=false;void recy(int a,float b,boolean c,int d){}void recx(int a,float b,int c){}void recz(int a,float b,int c){}}
class xtGraphics {int[] dcrashes=new int[8];boolean lan=false;boolean[] isbot=new boolean[8];void crash(float a,int b){}int multion=0,im=0,beststunt=0;void skid(int s,float v){} void gscrape(int a,int b,int c){} void scrape(int a,int b,int c){} }
class ContO {
 int x=-300,y=206,z=0,xz=0,xy=0,zy=0,wxz=0,wzy=0,grat=44;
 int maxR=220;int npl=0;Plane[] p=new Plane[0];
 int[] keyx={-65,65,-65,65},keyz={55,55,-147,-147};
 Medium m;
 void dust(int wheel,float x,float y,float z,int vx,int vz,float size,int tilt,boolean capsized){
  boolean blocked=(tilt>5&&(wheel==0||wheel==2))||(tilt< -5&&(wheel==1||wheel==3));
  float v=(float)((Math.sqrt(vx*vx+vz*vz)-40.0)/160.0);
  if(v>1.0)v=1.0f;if(v>0.2&&!blocked&&!capsized)m.random();
 }
 void sprk(float a,float b,float c,float d,float e,float f,int g){}
}

class Plane {
 int[] oc={133,186,255};
 Plane(Medium m,Trackers t,int[] x,int[] z,int[] y,int count,int[] color,int glass,int gr,int fs,
    int wx,int wy,int wz,int disline,int bfase,boolean road,int light,boolean solo) {
    this(java.util.Arrays.copyOf(x,count),java.util.Arrays.copyOf(y,count),java.util.Arrays.copyOf(z,count));
    this.oc=color.clone();this.c=color.clone();this.glass=glass;this.gr=gr;this.wz=wz;
 }
 int n,wz=0,bfase=0,glass=0,chip=0,gr=0;float ctmag=0;boolean nocol=false;int[] ox,oy,oz,c={133,186,255};float[] hsb={0.59f,0.48f,1.0f};
 Plane(int[] x,int[] y,int[] z){ox=x;oy=y;oz=z;n=x.length;}
}
