class Runner {
 public static void main(String[] args){
  Medium m=new Medium();Mad mad=new Mad(new CarDefine(),m,new Record(),new xtGraphics(),0);mad.power=98;
  ContO body=new ContO();body.m=m;
  mad.forca=((float)Math.sqrt(body.keyz[0]*body.keyz[0]+body.keyx[0]*body.keyx[0])+(float)Math.sqrt(body.keyz[1]*body.keyz[1]+body.keyx[1]*body.keyx[1])+(float)Math.sqrt(body.keyz[2]*body.keyz[2]+body.keyx[2]*body.keyx[2])+(float)Math.sqrt(body.keyz[3]*body.keyz[3]+body.keyx[3]*body.keyx[3]))/10000.0f*(float)(mad.cd.bounce[0]-0.3);
  Trackers t=new Trackers();t.sect=new int[1][1][0];
  String scenario=args.length==0?"flat":args[0];
  if(scenario.equals("ramp")||scenario.equals("wall")){
   t.sect=new int[][][]{{{0}}};t.nt=1;
   t.x[0]=0;t.y[0]=-200;t.z[0]=8000;t.radx[0]=1000;t.rady[0]=600;t.radz[0]=1500;t.zy[0]=-15;
   if(scenario.equals("wall")){t.y[0]=0;t.z[0]=4000;t.radx[0]=2000;t.rady[0]=1000;t.radz[0]=100;t.zy[0]=90;}
  }
  if(scenario.equals("air"))body.y=-1000;
  if(scenario.equals("rear")){body.y=40;mad.pzy=45;for(int wheel=0;wheel<4;wheel++)mad.scy[wheel]=80.0f;}
  if(scenario.startsWith("drop:")||scenario.startsWith("landing:")){
   String[] angles=scenario.split(":");body.y=-800;
   body.xy=mad.pxy=Integer.parseInt(angles[1]);body.zy=mad.pzy=Integer.parseInt(angles[2]);
   java.util.Arrays.fill(mad.scy,80.0f);
  }
  CheckPoints cp=new CheckPoints();
  if(scenario.startsWith("rough:")) {
   String[] parts=scenario.split(":");mad.cn=Integer.parseInt(parts[2]);
   t.nt=1;t.sect=new int[][][]{{{0}}};t.y[0]=250;t.radx[0]=100000;t.radz[0]=100000;t.rady[0]=0;
   t.skd[0]=Integer.parseInt(parts[1]);
   mad.forca=((float)Math.sqrt(body.keyz[0]*body.keyz[0]+body.keyx[0]*body.keyx[0])+(float)Math.sqrt(body.keyz[1]*body.keyz[1]+body.keyx[1]*body.keyx[1])+(float)Math.sqrt(body.keyz[2]*body.keyz[2]+body.keyx[2]*body.keyx[2])+(float)Math.sqrt(body.keyz[3]*body.keyz[3]+body.keyx[3]*body.keyx[3]))/10000.0f*(float)(mad.cd.bounce[mad.cn]-0.3);
  }
  if(scenario.startsWith("kick:")) {
   body.x=0;mad.speed=200;mad.mtouch=true;mad.wtouch=true;
   java.util.Arrays.fill(mad.scz,200.0f);
   java.util.Arrays.fill(mad.scy,-Float.parseFloat(scenario.split(":")[1]));
  }
  for(int frame=0;frame<(scenario.startsWith("kick:")?3:scenario.startsWith("landing:")?24:240);frame++){
   int bits=scenario.equals("flat")?(frame<120?1:frame<180?5:frame<210?18:1):1;
   if(scenario.equals("air"))bits=frame<15?17:5;
   if(scenario.startsWith("drop:")||scenario.startsWith("landing:"))bits=0;
   Control c=new Control();c.up=(bits&1)!=0;c.down=(bits&2)!=0;c.left=(bits&4)!=0;c.right=(bits&8)!=0;c.handb=(bits&16)!=0;
   mad.power=98;mad.drive(c,body,t,cp);
   System.out.printf("%d,%d,%d,%d,%d,%d,%d,%08x,%d,%d,%d,%d,%d,%d",bits,body.x,body.y,body.z,body.xz,body.xy,body.zy,Float.floatToRawIntBits(mad.speed),mad.pxy,mad.pzy,mad.mtouch?1:0,mad.wtouch?1:0,body.wxz,m.cntrn);
   if(scenario.startsWith("rough:")||scenario.startsWith("landing:")||scenario.startsWith("drop:")||scenario.startsWith("kick:"))for(float[] velocities:new float[][]{mad.scx,mad.scy,mad.scz})for(float value:velocities)System.out.printf(",%08x",Float.floatToRawIntBits(value));
   System.out.println();
  }
 }
}
