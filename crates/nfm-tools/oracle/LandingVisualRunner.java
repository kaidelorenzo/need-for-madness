// Joint angle, wheel-rate and support observations for neutral flat landings.
// Mad.drive and sourceStunts are unmodified extracted methods.
class LandingVisualRunner {
 public static void main(String[] args)throws Exception {
  ModelRunner model=new ModelRunner();try(java.io.PrintStream sink=new java.io.PrintStream(java.io.OutputStream.nullOutputStream())){model.output=sink;model.run(args[0]);}
  Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
  ContO body=LandingStepRunner.initialize(mad,model,args);Trackers trackers=LandingMatrixRunner.trackers(0);CheckPoints checkpoints=new CheckPoints();
  System.out.println("tick,roll,pitch,visual_roll,visual_pitch,y,vy0,vy1,vy2,vy3,contact,full");
  // Optional controlled handoff: warm up through two original updates, then
  // lift the same partial landing without changing its velocity or orientation.
  if(args.length>10) {
   for(int i=0;i<2;i++)advance(mad,body,trackers,checkpoints);
   body.y-=Integer.parseInt(args[10]);row(0,mad,body);
  }
  for(int tick=1;tick<=Integer.parseInt(args[3]);tick++) {
   advance(mad,body,trackers,checkpoints);row(tick,mad,body);
  }
 }
 static void advance(Mad mad,ContO body,Trackers trackers,CheckPoints checkpoints) {
  mad.power=98;Control control=LandingStepRunner.controls(0);mad.drive(control,body,trackers,checkpoints);mad.sourceStunts(control,body,checkpoints);
 }
 static void row(int tick,Mad mad,ContO body) {
  System.out.println(tick+","+mad.pxy+","+mad.pzy+","+body.xy+","+body.zy+","+body.y+","+mad.scy[0]+","+mad.scy[1]+","+mad.scy[2]+","+mad.scy[3]+","+(mad.wtouch?1:0)+","+(mad.mtouch?1:0));
 }
}
