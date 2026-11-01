// Execute original movement/collision code; no replacement physics formulas.
class BehaviorPolicyRunner {
 public static void main(String[] args) {
  System.out.println("kind,case,step,a,b,c,d");
  for(int scenario=0;scenario<4;scenario++) {
   Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
   ContO body=new ContO();body.m=mad.m;body.y=-1000000;
   mad.power=98;mad.loop=2;
   if(scenario==0){mad.ucomp=-2;mad.dcomp=4;}
   if(scenario==1){mad.dcomp=0.1f;}
   if(scenario==2){mad.lcomp=0.1f;}
   if(scenario==3){mad.rcomp=19.9f;}
   Control control=new Control();control.right=scenario==3;
   for(int step=0;step<3;step++) {
    mad.drive(control,body,LandingMatrixRunner.trackers(0),new CheckPoints());
    System.out.printf(java.util.Locale.ROOT,"air,%d,%d,%s,%s,%s,%s%n",scenario,step,mad.ucomp,mad.dcomp,mad.lcomp,mad.rcomp);
   }
  }
  Medium medium=new Medium();xtGraphics graphics=new xtGraphics();
  Mad a=new Mad(new CarDefine(),medium,new Record(),graphics,0);
  Mad b=new Mad(new CarDefine(),medium,new Record(),graphics,1);
  ContO first=new ContO(),second=new ContO();first.m=medium;second.m=medium;second.x=20;
  a.power=98;b.power=98;a.speed=100;b.speed=100;
  java.util.Arrays.fill(a.scz,120);java.util.Arrays.fill(b.scz,-30);
  a.colide(first,b,second);b.colide(second,a,first);
  System.out.printf("collision,0,0,%d,%d,%d,%d%n",a.dominate[1]?1:0,a.caught[1]?1:0,b.dominate[0]?1:0,b.caught[0]?1:0);
 }
}
