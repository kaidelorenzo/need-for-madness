// Joint angle, wheel-rate and support observations for neutral flat landings.
// Mad.drive and sourceStunts are unmodified extracted methods.
class LandingVisualRunner {
 public static void main(String[] args)throws Exception {
  ModelRunner model=new ModelRunner();try(java.io.PrintStream sink=new java.io.PrintStream(java.io.OutputStream.nullOutputStream())){model.output=sink;model.run(args[0]);}
  Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
  ContO body=LandingStepRunner.initialize(mad,model,args);Trackers trackers=LandingMatrixRunner.trackers(0);CheckPoints checkpoints=new CheckPoints();
  System.out.println("tick,roll,pitch,visual_roll,visual_pitch,y,vy0,vy1,vy2,vy3,contact,full");
  for(int tick=1;tick<=Integer.parseInt(args[3]);tick++) {
   mad.power=98;Control control=LandingStepRunner.controls(0);mad.drive(control,body,trackers,checkpoints);mad.sourceStunts(control,body,checkpoints);
   System.out.println(tick+","+mad.pxy+","+mad.pzy+","+body.xy+","+body.zy+","+body.y+","+mad.scy[0]+","+mad.scy[1]+","+mad.scy[2]+","+mad.scy[3]+","+(mad.wtouch?1:0)+","+(mad.mtouch?1:0));
  }
 }
}
