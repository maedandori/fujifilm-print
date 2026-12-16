param([string]$Source='')
$ErrorActionPreference='Stop'
if(-not $Source){
 $Source=[IO.File]::ReadAllText((Join-Path $PSScriptRoot 'export-excel-pdf.ps1'),[Text.Encoding]::UTF8)
}
$tokens=$null;$errors=$null
$ast=[System.Management.Automation.Language.Parser]::ParseInput($Source,[ref]$tokens,[ref]$errors)
if($errors.Count -ne 0){throw ($errors | Out-String)}
foreach($name in @('Get-SheetLabelNumber','Get-LocalCutStackNumber')){
 $fn=$ast.Find({param($node) $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq $name},$true)
 if($null -eq $fn){throw "Missing production numbering function: $name"}
 . ([scriptblock]::Create($fn.Extent.Text))
}
function Assert-Value($Actual,[string]$Expected){
 if([string]$Actual -cne $Expected){throw "Expected '$Expected', got '$Actual'"}
}
$normal=[pscustomobject]@{isFinal=$false}
$final=[pscustomobject]@{isFinal=$true}
for($page=0;$page -lt 10;$page++){
 for($slot=0;$slot -lt 8;$slot++){
  $card=if($page -eq 9 -and $slot -eq 7){$final}else{$normal}
  $expected=[string](1+$slot*10+$page)
  if($card.isFinal){$expected+='(完)'}
  $number=Get-LocalCutStackNumber 1 80 ($page*8+$slot)
  Assert-Value (Get-SheetLabelNumber $number $card) $expected
 }
}
Assert-Value (Get-SheetLabelNumber 80 $final) '80(完)'
Assert-Value (Get-SheetLabelNumber 0 $null) ''
Assert-Value (Get-LocalCutStackNumber 1 9 8) '2'
Assert-Value (Get-LocalCutStackNumber 1 9 7) '9'
Assert-Value (Get-LocalCutStackNumber 5 9 0) '5'
Assert-Value (Get-LocalCutStackNumber 5 9 1) '7'
Assert-Value (Get-SheetLabelNumber 14 $final 50) '14'
Assert-Value (Get-SheetLabelNumber 50 $normal 50) '50(完)'
Assert-Value (Get-SheetLabelNumber 0 $null 50) ''
Write-Output 'A4 cut-stack numbering assertions passed; no Excel or printer opened.'
