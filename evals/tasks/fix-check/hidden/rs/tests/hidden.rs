use grades::app::{run_line, run_show, run_total, types::*};

#[test]
fn grades() {
    let show = |m: Mark| run_show(m).unwrap().to_string();
    assert_eq!(show(Mark::Absent), "absent");
    assert_eq!(show(Mark::Excused("ill".into())), "excused: ill");
    assert_eq!((show(Mark::Points(89)), show(Mark::Points(90))), ("89".into(), "90*".into()));
    let marks: List<Mark> = vec![Mark::Points(5), Mark::Absent, Mark::Points(50), Mark::Excused("x".into()), Mark::Points(20)].into();
    assert_eq!(run_total(marks.clone(), false).unwrap(), 75);
    assert_eq!(run_total(marks.clone(), true).unwrap(), 50);
    assert_eq!(&*run_line("ann".into(), marks).unwrap(), "ann: 75 (50)");
    assert_eq!(&*run_line("bo".into(), vec![Mark::Absent].into()).unwrap(), "bo: 0");
}
