package main

import "testing"

func TestTenSheets(t *testing.T){
 j:=Job{ID:"test",Copies:1,StartNumber:1,Cards:make([]Card,80)}
 p,err:=plan(j,3)
 if err!=nil || len(p)!=4 {t.Fatalf("parts=%v err=%v",p,err)}
 want:=[]Part{{1,0,24,1,3},{1,24,24,4,6},{1,48,24,7,9},{1,72,8,10,10}}
 for i:=range want {if p[i]!=want[i] {t.Fatalf("part %d: got %+v want %+v",i,p[i],want[i])}}
}

func TestCopiesAndPartialSheet(t *testing.T){
 j:=Job{ID:"test",Copies:2,StartNumber:5,Cards:make([]Card,9)}
 p,err:=plan(j,1)
 if err!=nil || len(p)!=4 {t.Fatalf("parts=%v err=%v",p,err)}
 want:=[]Part{{1,0,8,5,5},{1,8,1,6,6},{2,0,8,7,7},{2,8,1,8,8}}
 for i:=range want {if p[i]!=want[i] {t.Fatalf("part %d: got %+v want %+v",i,p[i],want[i])}}
}

func TestDefaultsAndEmptyJob(t *testing.T){
 j,err:=parseJob([]byte(`{"jobId":"test"}`));if err!=nil {t.Fatal(err)}
 p,err:=plan(j,96)
 if err!=nil || len(p)!=1 || p[0]!=(Part{1,0,0,1,1}) {t.Fatalf("parts=%v err=%v",p,err)}
}

func TestRejectLimits(t *testing.T){
 for _,raw:=range []string{`{}`,`{"jobId":"test","copies":0}`,`{"jobId":"test","copies":101}`,`{"jobId":"test","startNumber":0}`} {if _,err:=parseJob([]byte(raw));err==nil {t.Fatalf("accepted %s",raw)}}
 if _,err:=plan(Job{},0);err==nil {t.Fatal("accepted max pages zero")}
}
