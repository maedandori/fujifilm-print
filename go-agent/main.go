// Dry-run prototype only: never claims jobs, updates agents or prints.
package main

import (
 "encoding/json"
 "errors"
 "flag"
 "fmt"
 "os"
)

const slotsPerSheet = 8

type Card struct {
 Name string `json:"name"`
 Color string `json:"color"`
 Quantity string `json:"quantity"`
 IsFinal bool `json:"isFinal"`
}

type Job struct {
 ID string `json:"jobId"`
 Copies int `json:"copies"`
 StartNumber int `json:"startNumber"`
 Cards []Card `json:"cards"`
 Cells map[string]*string `json:"cells"`
}

type Part struct {
 Copy int `json:"copy"`
 Offset int `json:"cardOffset"`
 CardCount int `json:"cardCount"`
 FirstSheet int `json:"firstSheet"`
 LastSheet int `json:"lastSheet"`
}

func parseJob(data []byte) (Job,error) {
 j:=Job{Copies:1,StartNumber:1}
 if err:=json.Unmarshal(data,&j); err!=nil { return Job{},err }
 if j.ID=="" || len(j.ID)>128 || j.Copies<1 || j.Copies>100 || j.StartNumber<1 || j.StartNumber>1000000 || len(j.Cards)>800 || len(j.Cells)>100 { return Job{},errors.New("invalid job limits") }
 return j,nil
}

func pages(n int) int { if n==0 {return 1}; return (n+slotsPerSheet-1)/slotsPerSheet }

func plan(j Job,maxPages int) ([]Part,error) {
 if maxPages<1 || maxPages>100 { return nil,errors.New("max PDF pages must be 1..100") }
 total:=pages(len(j.Cards)); per:=maxPages*slotsPerSheet
 var out []Part
 for copyNo:=0;copyNo<j.Copies;copyNo++ {
  for pageOffset:=0;pageOffset<total;pageOffset+=maxPages {
   offset:=pageOffset*slotsPerSheet
   n:=len(j.Cards)-offset
   if n>per {n=per}; if n<0 {n=0}
   first:=j.StartNumber+copyNo*total+pageOffset
   out=append(out,Part{Copy:copyNo+1,Offset:offset,CardCount:n,FirstSheet:first,LastSheet:first+pages(n)-1})
  }
 }
 return out,nil
}

func main(){
 file:=flag.String("job","","local job JSON file (dry-run only)")
 maxPages:=flag.Int("max-pages",96,"maximum sheets in one PDF")
 flag.Parse()
 if *file=="" {fmt.Fprintln(os.Stderr,"Provide -job; this program never prints.");os.Exit(2)}
 data,err:=os.ReadFile(*file)
 if err==nil {var j Job;j,err=parseJob(data);if err==nil {var p []Part;p,err=plan(j,*maxPages);if err==nil {err=json.NewEncoder(os.Stdout).Encode(p)}}}
 if err!=nil {fmt.Fprintln(os.Stderr,err);os.Exit(1)}
}
