within BuildingSimulatorReference;
block DistrictSupply "How warm the water in the network is: a straight line between its highest and lowest temperature"
  Modelica.Blocks.Interfaces.RealInput TOutdoor(unit = "K");
  Modelica.Blocks.Interfaces.RealOutput y(unit = "K");
protected
  Real share "From the coldest weather to the mildest";
equation
  share = min(1, max(0, (TOutdoor - 273.15 - TwoRooms.districtColdestOutdoor)
    /(TwoRooms.districtMildestOutdoor - TwoRooms.districtColdestOutdoor)));
  y = 273.15 + TwoRooms.districtHighest + share*(TwoRooms.districtLowest - TwoRooms.districtHighest);
end DistrictSupply;
