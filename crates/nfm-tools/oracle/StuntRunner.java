class StuntRunner {
 public static void main(String[] args) {
  for(int scenario=0;scenario<10;scenario++) {
   Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
   ContO body=new ContO();Control control=new Control();mad.power=75;mad.mtouch=true;
   if(scenario==0) { mad.speed=100; }
   if(scenario==1) { mad.speed=100;mad.xtpower=100; }
   if(scenario==2) { mad.capsized=true;mad.capcnt=29; }
   if(scenario==3) { mad.capsized=true; }
   if(scenario>=4&&scenario<=6) {
    mad.gtouch=true;mad.trcnt=7+scenario-4;mad.travxy=240;mad.travzy=360;mad.travxz=180;mad.surfer=true;
   }
   if(scenario==7) { mad.gtouch=true;mad.trcnt=10;mad.travxy=240; }
   if(scenario==8) { mad.mtouch=false;mad.loop=2;mad.ucomp=5.5f;mad.rcomp=6.5f;control.wall=0; }
   if(scenario==9) { mad.dest=true;mad.speed=100;mad.xtpower=20; }
   mad.sourceStunts(control,body,new CheckPoints());
   System.out.printf("%d,%08x",scenario,Float.floatToRawIntBits(mad.power));
   for(int value:new int[]{mad.xtpower,mad.capcnt,mad.trcnt,mad.srfcnt,mad.travxy,mad.travzy,mad.travxz,
    mad.rtab?1:0,mad.ftab?1:0,mad.btab?1:0,mad.surfer?1:0,body.y,mad.pxy,body.xy})System.out.print(","+value);
   System.out.println();
  }
 }
}
